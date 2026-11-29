//! Feature views: list, read, change, materialize, join in time, and read online values.

use axum::{
    Json,
    body::Bytes,
    extract::State,
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};

use super::service;
use crate::{
    compute::api::run_view,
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

async fn list(State(app): State<Shared>, ctx: WsCtx) -> Result<Json<Value>> {
    Ok(Json(json!({"items": service::list(&app, &ctx).await?})))
}

async fn get(State(app): State<Shared>, ctx: WsCtx) -> Result<Json<Value>> {
    Ok(Json(service::get(&app, &ctx, id(&ctx)?).await?))
}

async fn put(State(app): State<Shared>, ctx: WsCtx, body: Bytes) -> Result<StatusCode> {
    let definition =
        body_json(&body).map_err(|_| Error::Invalid("invalid feature view definition".into()))?;
    service::update(&app, &ctx, id(&ctx)?, definition).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn history(State(app): State<Shared>, ctx: WsCtx) -> Result<Json<Value>> {
    Ok(Json(
        json!({"items": service::history(&app, &ctx, id(&ctx)?).await?}),
    ))
}

async fn materialize(
    State(app): State<Shared>,
    ctx: WsCtx,
    body: Bytes,
) -> Result<(StatusCode, Json<crate::compute::api::RunView>)> {
    let req = if body.is_empty() {
        service::MaterializeRequest {
            start_ms: None,
            end_ms: None,
            target: None,
        }
    } else {
        body_json(&body)?
    };
    let run = service::materialize(&app, &ctx, id(&ctx)?, req).await?;
    Ok((StatusCode::ACCEPTED, Json(run_view(&run, false))))
}

async fn historical(
    State(app): State<Shared>,
    ctx: WsCtx,
    body: Bytes,
) -> Result<(StatusCode, Json<crate::compute::api::RunView>)> {
    let run = service::historical(&app, &ctx, body_json(&body)?).await?;
    Ok((StatusCode::ACCEPTED, Json(run_view(&run, false))))
}

async fn online(State(app): State<Shared>, ctx: WsCtx, body: Bytes) -> Result<Response> {
    let answer = service::read_online(&app, &ctx, body_json(&body)?).await?;
    Ok(([(header::CACHE_CONTROL, "no-store")], Json(answer)).into_response())
}

#[must_use]
pub fn routes() -> Routes {
    Routes::new()
        .get("/api/v1/workspaces/{ws}/features", list)
        .post("/api/v1/workspaces/{ws}/features/online", online)
        .post("/api/v1/workspaces/{ws}/features/historical", historical)
        .get("/api/v1/workspaces/{ws}/features/{id}", get)
        .put("/api/v1/workspaces/{ws}/features/{id}", put)
        .get("/api/v1/workspaces/{ws}/features/{id}/runs", history)
        .post(
            "/api/v1/workspaces/{ws}/features/{id}/materialize",
            materialize,
        )
}
