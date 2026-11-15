//! How the AI gateway (`ai::gateway`) speaks to `MLflow` (proposal 0015): as this server for management (after its own checks on the person), and
//! as the person for calls to a model, so `MLflow`'s own roles hold too and its traces name them. Nothing else of `MLflow` is reachable from there.

use reqwest::Method;
use serde_json::Value;

use super::{
    native::{self, IDENTITY, WORKSPACE, identity_header, within},
    service::{client, send},
};
use crate::kernel::{
    error::{Error, Result},
    state::App,
};

/// Is `MLflow` running with its own roles and workspaces here? The gateway needs that: without it there is no way to keep one workspace's
/// endpoints and keys from another's.
#[must_use]
pub fn enabled(app: &App) -> bool {
    native::enabled(app) && app.mlflow_url.is_some()
}

/// The refusal when it is not.
#[must_use]
pub fn not_set_up() -> Error {
    Error::Unavailable(
        "the AI gateway needs MLflow with its own access control (LOAMZ_DATA_MLFLOW_DOOR_KEY_REF)"
            .into(),
    )
}

/// One management call about a workspace, as this server.
///
/// # Errors
/// `MLflow` is not set up, did not answer, or refused.
pub async fn call(
    app: &App,
    workspace: &str,
    method: Method,
    path: &str,
    query: &[(&str, &str)],
    body: Option<&Value>,
) -> Result<Value> {
    if !enabled(app) {
        return Err(not_set_up());
    }
    within(app, workspace, send(app, method, path, query, body)).await
}

/// A call to a model as the person: the raw answer, so a stream goes through as it comes. `path` is below `MLflow`'s own address.
///
/// # Errors
/// `MLflow` is not set up or did not answer.
pub async fn invoke(
    app: &App,
    workspace: &str,
    person: &str,
    path: &str,
    body: Vec<u8>,
    accept: &str,
) -> Result<reqwest::Response> {
    let (Some(base), Some(identity)) = (app.mlflow_url.as_deref(), identity_header(app, person))
    else {
        return Err(not_set_up());
    };
    client()
        .post(format!(
            "{}/{}",
            base.trim_end_matches('/'),
            path.trim_start_matches('/')
        ))
        .header(IDENTITY, identity)
        .header(WORKSPACE, workspace)
        .header(reqwest::header::CONTENT_TYPE, "application/json")
        .header(reqwest::header::ACCEPT, accept)
        .body(body)
        .send()
        .await
        .map_err(|e| {
            tracing::warn!(error = %e, "MLflow did not answer a gateway call");
            Error::Unavailable("MLflow did not answer".into())
        })
}
