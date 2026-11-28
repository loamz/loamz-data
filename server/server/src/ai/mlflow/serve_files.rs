//! The files of the model a serving run loads (proposal 0017). A serve run is leased to an agent, which asks here for the model's files and
//! starts its scoring server from them. The agent's own secret is the only key, and it opens only its live serve run: leased, not ended,
//! and while the endpoint's owner may still read the registered model (checked as at heartbeat). Anything else is "not found".
//!
//! The version is fixed once per run: the first call turns an alias into a version and the run keeps it (`compute::serving`), so every file
//! comes from one version and the endpoint's status can say which. The files are the logged model's, kept by the gateway
//! (`artifacts.rs`) and unchangeable once it was finalized READY.

use axum::{
    Json,
    body::Body,
    extract::{Path, State},
    response::{IntoResponse, Response},
};
use reqwest::Method;
use serde_json::{Value, json};

use super::{
    model::{self, valid_artifact_path},
    native,
    service::{missing, send},
    store,
};
use crate::{
    compute::{
        api::Agent,
        model::Target,
        serving::{
            model::Resolved,
            service::{self as serving, Lease},
        },
    },
    governance::audit::{model::Who, service as audit},
    kernel::{
        error::{Error, Result},
        http::Routes,
        state::{App, Shared},
    },
};

/// The version this run loads, as the registry names it now, and the logged model it is: made here, and finished.
async fn resolve(app: &App, lease: &Lease) -> Result<Resolved> {
    let upstream = native::up_name(&lease.workspace_id, &lease.model);
    let found = match (&lease.version, &lease.alias) {
        (Some(version), None) => {
            send(
                app,
                Method::GET,
                "api/2.0/mlflow/model-versions/get",
                &[("name", upstream.as_str()), ("version", version.as_str())],
                None,
            )
            .await
        }
        (None, Some(alias)) => {
            send(
                app,
                Method::GET,
                "api/2.0/mlflow/registered-models/alias",
                &[("name", upstream.as_str()), ("alias", alias.as_str())],
                None,
            )
            .await
        }
        _ => Err(missing()),
    }
    .map_err(|e| match e {
        Error::Unavailable(_) => e,
        _ => missing(),
    })?;
    let version = &found["model_version"];
    // Where a version points is what the gateway wrote (`models:/<m-id>`): the registry keeps no model id beside it.
    let logged = version["source"]
        .as_str()
        .and_then(model::model_of_source)
        .ok_or_else(missing)?;
    let number = version["version"]
        .as_str()
        .map(str::to_owned)
        .or_else(|| version["version"].as_i64().map(|n| n.to_string()))
        .filter(|n| !n.is_empty())
        .ok_or_else(missing)?;
    if version["status"].as_str().is_some_and(|s| s != "READY") {
        return Err(missing());
    }
    let pool = app.db.pool();
    if store::securable_of(pool, &lease.workspace_id, "logged_model", logged)
        .await?
        .is_none()
        || !store::model_is_ready(pool, &lease.workspace_id, logged).await?
    {
        return Err(missing());
    }
    Ok(Resolved {
        version: number,
        logged_model: logged.to_owned(),
    })
}

/// The version of the run, fixed at the first call.
async fn version_of(app: &App, lease: &Lease) -> Result<Resolved> {
    if let Some(done) = &lease.resolved {
        return Ok(done.clone());
    }
    let resolved = native::within(app, &lease.workspace_id, resolve(app, lease)).await?;
    serving::fix(app, lease, resolved).await
}

/// `{"version", "logged_model", "files": [{"path", "size"}]}` for the run's model.
///
/// # Errors
/// Not found (not this agent's live serve run, the owner may not read the model, or the version is gone).
pub async fn list(app: &App, target: &Target, run: &str) -> Result<Value> {
    let lease = serving::lease(app, target, run).await?;
    let fixed = version_of(app, &lease).await?;
    let held =
        store::artifacts_under(app.db.pool(), &lease.workspace_id, &fixed.logged_model, "").await?;
    let files: Vec<Value> = held
        .iter()
        .map(|a| json!({"path": a.path, "size": a.bytes}))
        .collect();
    Ok(json!({"version": fixed.version, "logged_model": fixed.logged_model, "files": files}))
}

/// One file of the run's model, to be sent as it is, and the entry in the audit log that it was read.
///
/// # Errors
/// As [`list`], and the file is not one of the model.
pub async fn file(app: &App, target: &Target, run: &str, path: &str) -> Result<(Body, u64)> {
    if !valid_artifact_path(path) {
        return Err(missing());
    }
    let lease = serving::lease(app, target, run).await?;
    let fixed = version_of(app, &lease).await?;
    let held = store::artifacts_under(
        app.db.pool(),
        &lease.workspace_id,
        &fixed.logged_model,
        path,
    )
    .await?
    .into_iter()
    .find(|a| a.path == path)
    .ok_or_else(missing)?;
    let (stream, size) = app
        .places
        .open(&held.folder, &held.key)
        .await
        .map_err(super::artifacts::file_error)?;
    audit::record(
        app,
        &lease.org_id,
        &Who::system(""),
        "serving.model.read",
        &format!(
            "endpoint {} model {} version {} file {path}",
            lease.endpoint_id, fixed.logged_model, fixed.version
        ),
        "ok",
    )
    .await?;
    Ok((Body::from_stream(stream), size))
}

async fn files_list(
    State(app): State<Shared>,
    Agent(target): Agent,
    Path(run): Path<String>,
) -> Result<Json<Value>> {
    Ok(Json(list(&app, &target, &run).await?))
}

async fn files_get(
    State(app): State<Shared>,
    Agent(target): Agent,
    Path((run, path)): Path<(String, String)>,
) -> Result<Response> {
    let (body, size) = file(&app, &target, &run, &path).await?;
    Ok(super::api::download(body, size).into_response())
}

/// The agent's routes for a serve run's model files.
#[must_use]
pub fn routes() -> Routes {
    Routes::new()
        .get("/api/v1/agent/serve/{run}/files", files_list)
        .get("/api/v1/agent/serve/{run}/files/{*path}", files_get)
}
