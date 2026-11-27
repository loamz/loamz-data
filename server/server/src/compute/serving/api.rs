//! Endpoint definitions, status, and start and stop requests.

use axum::{Json, body::Bytes, extract::State, http::StatusCode};
use serde_json::{Value, json};

use super::service;
use crate::{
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

#[must_use]
pub fn routes() -> Routes {
    Routes::new()
        .get("/api/v1/workspaces/{ws}/serving", list)
        .get("/api/v1/workspaces/{ws}/serving/{id}", get)
        .put("/api/v1/workspaces/{ws}/serving/{id}", put)
        .post("/api/v1/workspaces/{ws}/serving/{id}/start", start)
        .post("/api/v1/workspaces/{ws}/serving/{id}/stop", stop)
}
