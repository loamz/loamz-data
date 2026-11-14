//! Function tool discovery.
use super::service;
use crate::{
    governance::context::WsCtx,
    kernel::{error::Result, http::Routes, state::Shared},
};
use axum::{Json, extract::State};
use serde_json::{Value, json};

async fn list(State(app): State<Shared>, ctx: WsCtx) -> Result<Json<Value>> {
    Ok(Json(json!({"items": service::list(&app, &ctx).await?})))
}

#[must_use]
pub fn routes() -> Routes {
    Routes::new().get("/api/v1/workspaces/{ws}/functions", list)
}
