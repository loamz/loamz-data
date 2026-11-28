//! Where a program (or MLflow's own Playground, by `playground.rs`) calls a model as the person (proposal 0015): the OpenAI shape in and out, the endpoint's name as `model`.
//! This checks the caller may use the endpoint (a workspace admin, or given access), brings their roles in MLflow up to date, and forwards the call
//! to MLflow as them, so MLflow holds them to its own roles, traces the call under their name and applies its budgets. Answers stream through.

use std::{
    collections::HashMap,
    sync::{Mutex, OnceLock},
};

use axum::{
    Json,
    body::{Body, Bytes},
    extract::State,
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};

use super::endpoints::endpoints_of;
use crate::{
    ai::mlflow::{
        gateway_access,
        gateway_client::{enabled, invoke, not_set_up},
        native,
    },
    governance::{context::WsCtx, orgs::service as orgs, workspaces},
    kernel::{
        error::{Error, Result},
        http::Routes,
        now_ms,
        state::{App, Shared},
    },
};

/// The largest request body: a prompt, not a file.
const MAX_BODY: usize = 1024 * 1024;
/// How long a person's roles in MLflow are trusted before the access list is read again.
const SYNC_MS: i64 = 60_000;

static SYNCED: OnceLock<Mutex<HashMap<String, i64>>> = OnceLock::new();

/// Forgets that anyone in the workspace was brought up to date, so the next call reads the access list again.
pub fn forget_synced(workspace: &str) {
    let prefix = format!("{workspace}:");
    SYNCED
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .retain(|k, _| !k.starts_with(&prefix));
}

pub(super) async fn ensure_synced(app: &App, c: &WsCtx) -> Result<()> {
    let key = format!("{}:{}", c.workspace.id, c.identity.subject);
    let now = now_ms();
    let fresh = SYNCED
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .get(&key)
        .is_some_and(|at| now - at < SYNC_MS);
    if !fresh {
        // `MLflow`'s roles are the person's own, for their browser as much as for an agent: they never take the narrower standing of the pair.
        if c.identity.actor.is_some() {
            let mut identity = c.identity.clone();
            identity.actor = None;
            let (workspace, standing) =
                workspaces::service::open(app, &identity, &c.workspace.id).await?;
            let sides = orgs::sides(app, &identity, &workspace.org_id).await?;
            let alone = WsCtx {
                identity,
                workspace,
                standing,
                sides,
                params: HashMap::new(),
            };
            native::sync_person(app, &alone).await?;
        } else {
            native::sync_person(app, c).await?;
        }
        SYNCED
            .get_or_init(Mutex::default)
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(key, now);
    }
    Ok(())
}

/// The endpoints the caller may use, as MLflow lists them.
pub(super) async fn usable(app: &App, c: &WsCtx) -> Result<Vec<Value>> {
    let all = endpoints_of(app, &c.workspace.id).await?;
    let ids: Vec<String> = all
        .iter()
        .filter_map(|e| e["endpoint_id"].as_str().map(str::to_owned))
        .collect();
    let may = gateway_access::usable_by_sides(app, c, &ids).await?;
    Ok(all
        .into_iter()
        .filter(|e| {
            e["endpoint_id"]
                .as_str()
                .is_some_and(|id| may.iter().any(|m| m == id))
        })
        .collect())
}

async fn models(State(app): State<Shared>, c: WsCtx) -> Result<Json<Value>> {
    if !enabled(&app) {
        return Err(not_set_up());
    }
    let mut data = Vec::new();
    for e in usable(&app, &c).await? {
        let id = e["endpoint_id"].as_str().unwrap_or_default();
        let (_, kind) = gateway_access::meta(&app, &c.workspace.id, id)
            .await?
            .unwrap_or_else(|| (String::new(), "chat".into()));
        let first = &e["model_mappings"][0]["model_definition"];
        data.push(json!({
            "id": e["name"],
            "object": "model",
            "provider": first["provider"],
            "model": first["model_name"],
            "kind": kind,
            "budget_left_usd": Value::Null,
        }));
    }
    Ok(Json(json!({"object": "list", "data": data})))
}

/// Before a call: the budgets that cover it (the workspace's, the person's, the endpoint's) must not be used up.
pub(super) async fn before_call(app: &App, c: &WsCtx, endpoint_id: &str) -> Result<()> {
    super::budgets::check(app, c, endpoint_id).await
}

/// Forwards one call. A refusal by MLflow of what the person may not use is "not found", as everywhere.
pub(super) async fn forward(
    app: &App,
    c: &WsCtx,
    body: &Bytes,
    embedding: bool,
) -> Result<Response> {
    if !enabled(app) {
        return Err(not_set_up());
    }
    if body.len() > MAX_BODY {
        return Err(Error::Invalid("the request is larger than 1 MiB".into()));
    }
    let request: Value = serde_json::from_slice(body)
        .map_err(|_| Error::Invalid("the request is not JSON".into()))?;
    let name = request["model"]
        .as_str()
        .ok_or_else(|| Error::Invalid("name the endpoint as `model`".into()))?
        .to_owned();
    let endpoint = usable(app, c)
        .await?
        .into_iter()
        .find(|e| e["name"] == name.as_str())
        .ok_or_else(|| Error::NotFound("not found".into()))?;
    ensure_synced(app, c).await?;
    before_call(app, c, endpoint["endpoint_id"].as_str().unwrap_or_default()).await?;
    let stream = request["stream"].as_bool().unwrap_or(false);
    let (path, payload) = if embedding {
        let safe = name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-.".contains(&b));
        if !safe {
            return Err(Error::NotFound("not found".into()));
        }
        (
            format!("gateway/{name}/mlflow/invocations"),
            serde_json::to_vec(&json!({"input": request["input"]}))
                .map_err(|_| Error::Invalid("the request is not JSON".into()))?,
        )
    } else {
        (
            "gateway/mlflow/v1/chat/completions".to_owned(),
            body.to_vec(),
        )
    };
    let reply = invoke(
        app,
        &c.workspace.id,
        &c.identity.subject,
        &path,
        payload,
        if stream {
            "text/event-stream"
        } else {
            "application/json"
        },
    )
    .await?;
    let status = StatusCode::from_u16(reply.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
    // What MLflow refuses for lack of a grant looks like nothing there; its own trouble is not the caller's.
    match status {
        StatusCode::FORBIDDEN | StatusCode::UNAUTHORIZED => {
            let _ = endpoint;
            return Err(Error::NotFound("not found".into()));
        }
        _ => {}
    }
    let content_type = reply
        .headers()
        .get(header::CONTENT_TYPE)
        .cloned()
        .unwrap_or_else(|| HeaderValue::from_static("application/json"));
    let mut response = Response::new(Body::from_stream(reply.bytes_stream()));
    *response.status_mut() = status;
    response
        .headers_mut()
        .insert(header::CONTENT_TYPE, content_type);
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(response.into_response())
}

async fn chat(State(app): State<Shared>, c: WsCtx, body: Bytes) -> Result<Response> {
    forward(&app, &c, &body, false).await
}

async fn embeddings(State(app): State<Shared>, c: WsCtx, body: Bytes) -> Result<Response> {
    forward(&app, &c, &body, true).await
}

#[must_use]
pub fn routes() -> Routes {
    Routes::new()
        .post("/api/v1/workspaces/{ws}/gateway/v1/chat/completions", chat)
        .post("/api/v1/workspaces/{ws}/gateway/v1/embeddings", embeddings)
        .get("/api/v1/workspaces/{ws}/gateway/v1/models", models)
}
