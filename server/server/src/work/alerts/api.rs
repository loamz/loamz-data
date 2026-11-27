//! Alerts HTTP routes.

use axum::{Json, body::Bytes, extract::State, http::StatusCode};
use serde_json::{Value, json};

use super::{
    model::{Draft, UpdateDraft},
    service,
};
use crate::{
    governance::context::WsCtx,
    kernel::{
        error::{Error, Result},
        http::{Routes, json as body_json},
        state::Shared,
    },
};

fn id(c: &WsCtx) -> Result<String> {
    c.params
        .get("id")
        .cloned()
        .ok_or_else(|| Error::Internal("the route has no id".into()))
}

async fn list(State(app): State<Shared>, c: WsCtx) -> Result<Json<Value>> {
    let items = service::list(&app, &c).await?;
    Ok(Json(json!({ "items": items })))
}

async fn create(
    State(app): State<Shared>,
    c: WsCtx,
    body: Bytes,
) -> Result<(StatusCode, Json<Value>)> {
    let draft = body_json::<Draft>(&body)?;
    let alert = service::create(&app, &c, draft).await?;
    Ok((StatusCode::CREATED, Json(json!(alert))))
}

async fn get(State(app): State<Shared>, c: WsCtx) -> Result<Json<Value>> {
    let alert = service::get(&app, &c, &id(&c)?).await?;
    Ok(Json(json!(alert)))
}

async fn update(State(app): State<Shared>, c: WsCtx, body: Bytes) -> Result<Json<Value>> {
    let draft = body_json::<UpdateDraft>(&body)?;
    let alert = service::update(&app, &c, &id(&c)?, draft).await?;
    Ok(Json(json!(alert)))
}

async fn delete(State(app): State<Shared>, c: WsCtx) -> Result<StatusCode> {
    service::delete(&app, &c, &id(&c)?).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn check_now(State(app): State<Shared>, c: WsCtx) -> Result<Json<Value>> {
    let alert = service::check_now(&app, &c, &id(&c)?).await?;
    Ok(Json(json!(alert)))
}

async fn pause(State(app): State<Shared>, c: WsCtx) -> Result<StatusCode> {
    service::pause(&app, &c, &id(&c)?).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn resume(State(app): State<Shared>, c: WsCtx) -> Result<StatusCode> {
    service::resume(&app, &c, &id(&c)?).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn history(State(app): State<Shared>, c: WsCtx) -> Result<Json<Value>> {
    let items = service::history(&app, &c, &id(&c)?).await?;
    Ok(Json(json!({ "items": items })))
}

pub fn routes() -> Routes {
    Routes::new()
        .get("/api/v1/workspaces/{ws}/alerts", list)
        .post("/api/v1/workspaces/{ws}/alerts", create)
        .get("/api/v1/workspaces/{ws}/alerts/{id}", get)
        .put("/api/v1/workspaces/{ws}/alerts/{id}", update)
        .delete("/api/v1/workspaces/{ws}/alerts/{id}", delete)
        .post("/api/v1/workspaces/{ws}/alerts/{id}/check", check_now)
        .put("/api/v1/workspaces/{ws}/alerts/{id}/pause", pause)
        .put("/api/v1/workspaces/{ws}/alerts/{id}/resume", resume)
        .get("/api/v1/workspaces/{ws}/alerts/{id}/history", history)
}
