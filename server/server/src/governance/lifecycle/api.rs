use axum::{Json, body::Bytes, extract::State, http::StatusCode};
use serde::{Deserialize, Serialize};
use utoipa::{OpenApi, ToSchema};

use super::service;
use crate::{
    governance::context::OrgCtx,
    kernel::{
        error::{Error, Result},
        http::{Routes, json as body_json},
        openapi::Problem,
        state::Shared,
    },
};

#[derive(Deserialize, ToSchema)]
struct Erase {
    subject: String,
}

#[derive(Serialize, ToSchema)]
struct EraseTask {
    task_id: String,
}

#[derive(Serialize, ToSchema)]
struct Task {
    id: String,
    kind: String,
    state: String,
    attempts: i64,
    last_error: String,
}

#[utoipa::path(
    post, path = "/api/v1/orgs/{org}/erase", operation_id = "lifecycle_erase", tag = "lifecycle", params(("org" = String, Path, description = "An organization id: the Keycloak organization id, or personal:<subject> for your own space.")), request_body = Erase,
    summary = "Erase a person's data in this organization. Account admins.",
    description = "Queues a durable task that removes everything the person owns, their files, grants, workspace assignments and admin rights, and checks it is gone. The audit trail is kept and uses stable organization-scoped pseudonyms for identities.",
    responses((status = 202, description = "An erase task was queued", body = EraseTask), (status = 400, description = "The request is not valid.", body = Problem, content_type = "application/problem+json"), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"))
)]
async fn erase(
    State(app): State<Shared>,
    c: OrgCtx,
    body: Bytes,
) -> Result<(StatusCode, Json<EraseTask>)> {
    let req: Erase = body_json(&body)?;
    let task = service::request_erase(&app, &c.identity, &c.org, &req.subject).await?;
    Ok((StatusCode::ACCEPTED, Json(EraseTask { task_id: task.id })))
}

fn id(params: &std::collections::HashMap<String, String>) -> Result<String> {
    params
        .get("id")
        .cloned()
        .ok_or_else(|| Error::Internal("the route has no id".into()))
}

#[utoipa::path(
    get, path = "/api/v1/orgs/{org}/tasks/{id}", operation_id = "lifecycle_task", tag = "lifecycle", params(("org" = String, Path, description = "An organization id: the Keycloak organization id, or personal:<subject> for your own space."), ("id" = String, Path)),
    summary = "The state of a drop or erase task. Account admins.",
    responses((status = 200, description = "OK", body = Task), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 403, description = "The caller lacks permission.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"))
)]
async fn task(State(app): State<Shared>, c: OrgCtx) -> Result<Json<Task>> {
    let id = id(&c.params)?;
    let t = service::task(&app, &c.identity, &c.org, &id).await?;
    Ok(Json(Task {
        id: t.id,
        kind: t.kind,
        state: t.state,
        attempts: t.attempts,
        last_error: t.last_error,
    }))
}

#[must_use]
pub fn routes() -> Routes {
    Routes::new()
        .post("/api/v1/orgs/{org}/erase", erase)
        .get("/api/v1/orgs/{org}/tasks/{id}", task)
}

/// This area's part of the `OpenAPI` document.
#[derive(OpenApi)]
#[openapi(paths(erase, task), components(schemas(Problem)))]
pub struct Doc;
