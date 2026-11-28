//! Endpoint definitions, status, and start and stop requests.

use axum::{
    Json,
    body::Bytes,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{relay, service};
use crate::{
    compute::api::Agent,
    governance::context::WsCtx,
    kernel::{
        error::{Error, Result},
        http::{Routes, json as body_json},
        state::Shared,
    },
};

fn id(ctx: &WsCtx) -> Result<&str> {
    ctx.params
        .get("id")
        .map(String::as_str)
        .ok_or_else(|| Error::NotFound("not found".into()))
}

async fn get(State(app): State<Shared>, ctx: WsCtx) -> Result<Json<Value>> {
    Ok(Json(service::get(&app, &ctx, id(&ctx)?).await?))
}

async fn put(State(app): State<Shared>, ctx: WsCtx, body: Bytes) -> Result<StatusCode> {
    service::update(&app, &ctx, id(&ctx)?, body_json(&body)?).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn list(State(app): State<Shared>, ctx: WsCtx) -> Result<Json<Value>> {
    Ok(Json(json!({"items": service::list(&app, &ctx).await?})))
}

async fn start(State(app): State<Shared>, ctx: WsCtx) -> Result<Json<Value>> {
    Ok(Json(service::start(&app, &ctx, id(&ctx)?).await?))
}

async fn stop(State(app): State<Shared>, ctx: WsCtx) -> Result<Json<Value>> {
    Ok(Json(service::stop(&app, &ctx, id(&ctx)?).await?))
}

#[derive(Deserialize)]
struct LogsParams {
    tail: Option<usize>,
}

async fn logs(
    State(app): State<Shared>,
    ctx: WsCtx,
    Query(query): Query<LogsParams>,
) -> Result<Response> {
    let lines = service::logs(&app, &ctx, id(&ctx)?, query.tail.unwrap_or(200)).await?;
    Ok((
        [(header::CACHE_CONTROL, "no-store")],
        Json(json!({"lines": lines})),
    )
        .into_response())
}

async fn invoke(
    State(app): State<Shared>,
    ctx: WsCtx,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response> {
    if !headers
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(relay::json_content_type)
    {
        return Err(Error::Invalid(
            "a scoring request needs Content-Type application/json".into(),
        ));
    }
    let (status, answer) = relay::invoke(&app, &ctx, id(&ctx)?, &body).await?;
    let status = StatusCode::from_u16(status)
        .map_err(|_| Error::Internal("invalid saved scoring response status".into()))?;
    Ok((
        status,
        [
            (header::CONTENT_TYPE, "application/json"),
            (header::CACHE_CONTROL, "no-store"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        answer,
    )
        .into_response())
}

#[derive(Deserialize)]
struct NextParams {
    wait_s: Option<u64>,
}

async fn next(
    State(app): State<Shared>,
    Agent(target): Agent,
    Path(run): Path<String>,
    Query(params): Query<NextParams>,
) -> Result<Response> {
    Ok(
        match relay::next(&app, &target, &run, params.wait_s.unwrap_or(20)).await? {
            Some(request) => ([(header::CACHE_CONTROL, "no-store")], Json(request)).into_response(),
            None => StatusCode::NO_CONTENT.into_response(),
        },
    )
}

async fn respond(
    State(app): State<Shared>,
    Agent(target): Agent,
    Path((run, request)): Path<(String, String)>,
    body: Bytes,
) -> Result<StatusCode> {
    let answer = serde_json::from_slice(&body)
        .map_err(|_| Error::Invalid("invalid scoring response".into()))?;
    relay::respond(&app, &target, &run, &request, answer).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[must_use]
pub fn routes() -> Routes {
    Routes::new()
        .get("/api/v1/workspaces/{ws}/serving", list)
        .get("/api/v1/workspaces/{ws}/serving/{id}", get)
        .put("/api/v1/workspaces/{ws}/serving/{id}", put)
        .get("/api/v1/workspaces/{ws}/serving/{id}/logs", logs)
        .post("/api/v1/workspaces/{ws}/serving/{id}/start", start)
        .post("/api/v1/workspaces/{ws}/serving/{id}/stop", stop)
        .post("/api/v1/workspaces/{ws}/serving/{id}/invocations", invoke)
        .post("/api/v1/agent/serve/{run}/next", next)
        .post("/api/v1/agent/serve/{run}/respond/{id}", respond)
}
