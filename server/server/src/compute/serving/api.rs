//! Read and update a serving endpoint's definition.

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
    let (entry, definition) = service::get(&app, &ctx, id(&ctx)?).await?;
    Ok(Json(
        json!({"id": entry.id, "name": entry.name, "definition": definition}),
    ))
}

async fn put(State(app): State<Shared>, ctx: WsCtx, body: Bytes) -> Result<StatusCode> {
    service::update(&app, &ctx, id(&ctx)?, body_json(&body)?).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[must_use]
pub fn routes() -> Routes {
    Routes::new()
        .get("/api/v1/workspaces/{ws}/serving/{id}", get)
        .put("/api/v1/workspaces/{ws}/serving/{id}", put)
}
