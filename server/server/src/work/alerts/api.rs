//! Alerts HTTP routes.

use axum::{Json, body::Bytes, extract::State, http::StatusCode};
use serde::Serialize;
use utoipa::{OpenApi, ToSchema};

use super::{
    model::{Alert, AlertHistoryItem, Draft, UpdateDraft},
    service::{self, AlertView},
};
use crate::{
    governance::context::WsCtx,
    kernel::{
        error::{Error, Result},
        http::{Routes, json as body_json},
        openapi::Problem,
        state::Shared,
    },
};

fn id(c: &WsCtx) -> Result<String> {
    c.params
        .get("id")
        .cloned()
        .ok_or_else(|| Error::Internal("the route has no id".into()))
}

#[derive(Serialize, ToSchema)]
struct Alerts {
    items: Vec<AlertView>,
}

#[derive(Serialize, ToSchema)]
struct AlertHistory {
    items: Vec<AlertHistoryItem>,
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/alerts", operation_id = "alerts_list", tag = "alerts", params(("ws" = String, Path)),
    summary = "Alerts visible to the caller (their own, or shared, or all for workspace admins). What an alert asks and answers (`sql`, `condition`, `last_*`) is left out, and `redacted` is true, unless the caller owns it or may read every table it asks now; `notify` is the owner's alone.",
    responses((status = 200, description = "Alerts list", body = Alerts), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"))
)]
async fn list(State(app): State<Shared>, c: WsCtx) -> Result<Json<Alerts>> {
    let items = service::list(&app, &c).await?;
    Ok(Json(Alerts { items }))
}

#[utoipa::path(
    post, path = "/api/v1/workspaces/{ws}/alerts", operation_id = "alerts_create", tag = "alerts", params(("ws" = String, Path)), request_body = Draft,
    summary = "Create an alert on a query.",
    responses((status = 201, description = "Created", body = Alert), (status = 400, description = "The request is not valid.", body = Problem, content_type = "application/problem+json"), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 403, description = "The caller lacks permission.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"))
)]
async fn create(
    State(app): State<Shared>,
    c: WsCtx,
    body: Bytes,
) -> Result<(StatusCode, Json<Alert>)> {
    let draft = body_json::<Draft>(&body)?;
    let alert = service::create(&app, &c, draft).await?;
    Ok((StatusCode::CREATED, Json(alert)))
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/alerts/{id}", operation_id = "alerts_get", tag = "alerts", params(("ws" = String, Path), ("id" = String, Path)),
    summary = "One alert.",
    responses((status = 200, description = "The alert", body = AlertView), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"))
)]
async fn get(State(app): State<Shared>, c: WsCtx) -> Result<Json<AlertView>> {
    let alert = service::get(&app, &c, &id(&c)?).await?;
    Ok(Json(alert))
}

#[utoipa::path(
    put, path = "/api/v1/workspaces/{ws}/alerts/{id}", operation_id = "alerts_update", tag = "alerts", params(("ws" = String, Path), ("id" = String, Path)), request_body = UpdateDraft,
    summary = "Update an alert.",
    responses((status = 200, description = "Updated", body = Alert), (status = 400, description = "The request is not valid.", body = Problem, content_type = "application/problem+json"), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"))
)]
async fn update(State(app): State<Shared>, c: WsCtx, body: Bytes) -> Result<Json<Alert>> {
    let draft = body_json::<UpdateDraft>(&body)?;
    let alert = service::update(&app, &c, &id(&c)?, draft).await?;
    Ok(Json(alert))
}

#[utoipa::path(
    delete, path = "/api/v1/workspaces/{ws}/alerts/{id}", operation_id = "alerts_delete", tag = "alerts", params(("ws" = String, Path), ("id" = String, Path)),
    summary = "Delete an alert.",
    responses((status = 204, description = "Deleted"), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"))
)]
async fn delete(State(app): State<Shared>, c: WsCtx) -> Result<StatusCode> {
    service::delete(&app, &c, &id(&c)?).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    post, path = "/api/v1/workspaces/{ws}/alerts/{id}/check", operation_id = "alerts_check_now", tag = "alerts", params(("ws" = String, Path), ("id" = String, Path)),
    summary = "Check an alert now. Its owner only (it runs with the owner's data rights).",
    responses((status = 200, description = "Checked", body = AlertView), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"))
)]
async fn check_now(State(app): State<Shared>, c: WsCtx) -> Result<Json<AlertView>> {
    let alert = service::check_now(&app, &c, &id(&c)?).await?;
    Ok(Json(alert))
}

#[utoipa::path(
    put, path = "/api/v1/workspaces/{ws}/alerts/{id}/pause", operation_id = "alerts_pause", tag = "alerts", params(("ws" = String, Path), ("id" = String, Path)),
    summary = "Pause an alert.",
    responses((status = 204, description = "Paused"), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"))
)]
async fn pause(State(app): State<Shared>, c: WsCtx) -> Result<StatusCode> {
    service::pause(&app, &c, &id(&c)?).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    put, path = "/api/v1/workspaces/{ws}/alerts/{id}/resume", operation_id = "alerts_resume", tag = "alerts", params(("ws" = String, Path), ("id" = String, Path)),
    summary = "Resume an alert. Its owner only; an admin may pause or delete.",
    responses((status = 204, description = "Resumed"), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"))
)]
async fn resume(State(app): State<Shared>, c: WsCtx) -> Result<StatusCode> {
    service::resume(&app, &c, &id(&c)?).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/alerts/{id}/history", operation_id = "alerts_history", tag = "alerts", params(("ws" = String, Path), ("id" = String, Path)),
    summary = "History of check runs for an alert.",
    responses((status = 200, description = "Alert check history", body = AlertHistory), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"))
)]
async fn history(State(app): State<Shared>, c: WsCtx) -> Result<Json<AlertHistory>> {
    let items = service::history(&app, &c, &id(&c)?).await?;
    Ok(Json(AlertHistory { items }))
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

/// This area's part of the `OpenAPI` document.
#[derive(OpenApi)]
#[openapi(
    paths(list, create, get, update, delete, check_now, pause, resume, history),
    components(schemas(Problem))
)]
pub struct Doc;
