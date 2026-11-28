//! The `MLflow` tracking address: `/api/v1/workspaces/{ws}/mlflow`. Point the standard client at it (`MLFLOW_TRACKING_URI`) with a Loamz
//! access token (`MLFLOW_TRACKING_TOKEN`). One wildcard route per method, and [`model::route`] decides what exists below it: anything
//! else answers 404. Errors are in `MLflow`'s own shape so the client understands them.

use axum::{
    Json,
    body::{Body, Bytes},
    extract::{RawQuery, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};

use super::{artifacts, model, otlp, service};
use crate::{
    governance::context::WsCtx,
    kernel::{error::Error, http::Routes, state::Shared},
};

/// An error as `MLflow`'s client reads it: `{"error_code", "message"}`.
pub(super) struct Refused(pub(super) Error);

impl From<Error> for Refused {
    fn from(e: Error) -> Self {
        Self(e)
    }
}

impl IntoResponse for Refused {
    fn into_response(self) -> Response {
        let (status, code, message) = match &self.0 {
            Error::Invalid(m) | Error::Unsupported(m) => (
                StatusCode::BAD_REQUEST,
                "INVALID_PARAMETER_VALUE",
                m.clone(),
            ),
            Error::Unauthorized => (
                StatusCode::UNAUTHORIZED,
                "UNAUTHENTICATED",
                "sign in first".to_owned(),
            ),
            Error::NotFound(m) => (StatusCode::NOT_FOUND, "RESOURCE_DOES_NOT_EXIST", m.clone()),
            Error::Denied(_) => (
                StatusCode::FORBIDDEN,
                "PERMISSION_DENIED",
                "you do not have permission to do that".to_owned(),
            ),
            Error::TooLarge => (
                StatusCode::PAYLOAD_TOO_LARGE,
                "INVALID_PARAMETER_VALUE",
                "that is more than a run may keep".to_owned(),
            ),
            Error::Conflict(m) => (
                StatusCode::BAD_REQUEST,
                "RESOURCE_ALREADY_EXISTS",
                m.clone(),
            ),
            Error::TooManyRequests(m) => (
                StatusCode::TOO_MANY_REQUESTS,
                "REQUEST_LIMIT_EXCEEDED",
                m.clone(),
            ),
            Error::Unavailable(m) => (
                StatusCode::SERVICE_UNAVAILABLE,
                "TEMPORARILY_UNAVAILABLE",
                m.clone(),
            ),
            other => {
                tracing::warn!(error = ?other, "an MLflow gateway request failed");
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "INTERNAL_ERROR",
                    "something went wrong on our side".to_owned(),
                )
            }
        };
        (
            status,
            Json(json!({"error_code": code, "message": message})),
        )
            .into_response()
    }
}

pub(super) fn pairs(query: Option<String>) -> Vec<(String, String)> {
    query
        .map(|q| {
            reqwest::Url::parse(&format!("http://x/?{q}"))
                .map(|u| {
                    u.query_pairs()
                        .map(|(k, v)| (k.into_owned(), v.into_owned()))
                        .collect()
                })
                .unwrap_or_default()
        })
        .unwrap_or_default()
}

/// A file is sent as a download that a browser may not guess the type of: it is data, never a page.
pub(super) fn download(body: Body, size: u64) -> Response {
    let mut res = Response::new(body);
    let h = res.headers_mut();
    h.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/octet-stream"),
    );
    h.insert(
        header::CONTENT_DISPOSITION,
        HeaderValue::from_static("attachment"),
    );
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    h.insert(header::CONTENT_LENGTH, HeaderValue::from(size));
    res
}

/// A run's files: the gateway serves these itself, and the body is streamed, never held.
async fn files(
    call: model::ArtifactCall<'_>,
    app: &Shared,
    c: &WsCtx,
    query: Option<String>,
    headers: &HeaderMap,
    body: Body,
) -> Result<Response, Refused> {
    Ok(match call {
        model::ArtifactCall::List => {
            Json(artifacts::list(app, c, &pairs(query)).await?).into_response()
        }
        model::ArtifactCall::Get(path) => {
            let (stream, size) = artifacts::get(app, c, path).await?;
            download(stream, size)
        }
        model::ArtifactCall::Put(path) => {
            let declared = headers
                .get(header::CONTENT_LENGTH)
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.parse::<u64>().ok());
            Json(artifacts::put(app, c, path, declared, body).await?).into_response()
        }
        model::ArtifactCall::Delete(path) => {
            Json(artifacts::delete(app, c, path).await?).into_response()
        }
    })
}

async fn handle(
    method: &'static str,
    app: Shared,
    c: WsCtx,
    query: Option<String>,
    headers: HeaderMap,
    body: Body,
) -> Result<Response, Refused> {
    let workspace = c.workspace.id.clone();
    let a = app.clone();
    super::native::ensure_workspace(&a, &workspace).await?;
    super::native::within(
        &a,
        &workspace,
        handle_in(method, app, c, query, headers, body),
    )
    .await
}

async fn handle_in(
    method: &'static str,
    app: Shared,
    c: WsCtx,
    query: Option<String>,
    headers: HeaderMap,
    body: Body,
) -> Result<Response, Refused> {
    let path = c.params.get("path").cloned().unwrap_or_default();
    if method == "POST" && path.trim_matches('/') == "v1/traces" {
        otlp::ingest(&app, &c, &headers, body).await?;
        return Ok(otlp::answer());
    }
    if let Some(call) = model::artifact_route(method, &path) {
        return files(call, &app, &c, query, &headers, body).await;
    }
    let op = model::route(method, &path).ok_or_else(|| Error::NotFound("not found".into()))?;
    let body: Bytes = axum::body::to_bytes(body, service::MAX_BODY)
        .await
        .map_err(|_| Error::Invalid("the request is too large".into()))?;
    let content_type = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok());
    if op == model::Op::SkillVersionCreate
        && content_type.is_some_and(|ct| ct.to_ascii_lowercase().starts_with("multipart/form-data"))
    {
        let answer = super::skills::version_create_multipart(
            &app,
            &c,
            path.trim_matches('/'),
            content_type.unwrap_or("multipart/form-data"),
            body.to_vec(),
        )
        .await?;
        if let Err(e) = super::native::sync_person(&app, &c).await {
            tracing::warn!(error = ?e, "MLflow's roles could not be brought in step after a skill create");
        }
        return Ok(Json(answer).into_response());
    }
    let query = pairs(query);
    let json: Value = if body.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&body).map_err(|_| Error::Invalid("the body is not JSON".into()))?
    };
    let answer = Box::pin(service::handle(
        &app,
        &c,
        op,
        path.trim_matches('/'),
        &query,
        &json,
    ))
    .await?;
    // What a person has just made is theirs in `MLflow`'s own roles too, before they look at it there.
    let made = matches!(
        op,
        model::Op::ExperimentCreate
            | model::Op::RegisteredModelCreate
            | model::Op::SkillCreate
            | model::Op::SkillBulkRegister
            | model::Op::McpServerCreate
            | model::Op::McpServerVersionCreate
    );
    if made {
        let synced = super::native::sync_person(&app, &c).await;
        if let Err(e) = synced {
            tracing::warn!(error = ?e, "MLflow's roles could not be brought in step after a create");
        }
    }
    // `/version` is plain text; everything else is JSON.
    Ok(match answer {
        Value::String(text) if op == model::Op::Version => {
            ([(header::CONTENT_TYPE, "text/plain; charset=utf-8")], text).into_response()
        }
        other => Json(other).into_response(),
    })
}

/// The tracking routes: what the standard `mlflow` client calls, below one workspace.
#[must_use]
pub fn routes() -> Routes {
    let base = "/api/v1/workspaces/{ws}/mlflow/{*path}";
    Routes::new()
        .merge(super::serve_files::routes())
        .get(
            base,
            |State(app): State<Shared>,
             c: WsCtx,
             RawQuery(q): RawQuery,
             h: HeaderMap,
             body: Body| async move { handle("GET", app, c, q, h, body).await },
        )
        .post(
            base,
            |State(app): State<Shared>,
             c: WsCtx,
             RawQuery(q): RawQuery,
             h: HeaderMap,
             body: Body| async move { handle("POST", app, c, q, h, body).await },
        )
        .put(
            base,
            |State(app): State<Shared>,
             c: WsCtx,
             RawQuery(q): RawQuery,
             h: HeaderMap,
             body: Body| async move { handle("PUT", app, c, q, h, body).await },
        )
        .patch(
            base,
            |State(app): State<Shared>,
             c: WsCtx,
             RawQuery(q): RawQuery,
             h: HeaderMap,
             body: Body| async move { handle("PATCH", app, c, q, h, body).await },
        )
        .delete(
            base,
            |State(app): State<Shared>,
             c: WsCtx,
             RawQuery(q): RawQuery,
             h: HeaderMap,
             body: Body| async move { handle("DELETE", app, c, q, h, body).await },
        )
}
