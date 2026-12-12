//! The routes of pipelines: reading and changing a definition (a person's), and the two Airflow's operator uses to run a step (its own key).

use axum::{
    Json,
    body::Bytes,
    extract::{FromRequestParts, State},
    http::{StatusCode, header::AUTHORIZATION, request::Parts},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use utoipa::{OpenApi, ToSchema};

use super::{model::Definition, overview, service};
use crate::{
    governance::context::WsCtx,
    kernel::{
        error::{Error, Result},
        http::{Routes, json as body_json},
        openapi::Problem,
        state::Shared,
    },
};

#[derive(Serialize, ToSchema)]
struct Pipeline {
    id: String,
    name: String,
    owner: String,
    #[schema(required = true)]
    schedule: Option<String>,
    state: &'static str,
    paused: bool,
    definition: Definition,
}

#[derive(Serialize, ToSchema)]
struct PipelineUpdated {
    id: String,
    name: String,
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/pipelines/{id}", operation_id = "pipelines_get", tag = "pipelines", params(("ws" = String, Path), ("id" = String, Path)),
    summary = "A pipeline's definition",
    description = "Needs SELECT on the pipeline. A pipeline is made with `POST /securables` (kind `pipeline`, a `definition`); its steps and dependencies are data, and Airflow runs them (proposal 0014). The answer has `state` (`starting`, `active` or `paused`).",
    responses((status = 200, description = "The pipeline and its definition", body = Pipeline), (status = 404, description = "No such pipeline", body = Problem, content_type = "application/problem+json"))
)]
async fn get(State(app): State<Shared>, ctx: WsCtx) -> Result<Json<Pipeline>> {
    let id = ctx
        .params
        .get("id")
        .ok_or_else(|| Error::NotFound("not found".into()))?;
    let (entry, definition) = service::get(&app, &ctx, id).await?;
    let state = overview::state_of(&app, &ctx, id).await;
    Ok(Json(Pipeline {
        id: entry.id,
        name: entry.name,
        owner: entry.owner,
        schedule: definition.schedule.clone(),
        state,
        paused: state == "paused",
        definition,
    }))
}

#[utoipa::path(
    put, path = "/api/v1/workspaces/{ws}/pipelines/{id}", operation_id = "pipelines_put", tag = "pipelines", params(("ws" = String, Path), ("id" = String, Path)), request_body = Definition,
    summary = "Replace a pipeline's definition",
    description = "Needs MODIFY. The definition is checked against the published limits (50 steps, 200 dependencies, no cycles, five-field cron) and Airflow's file is written again.",
    responses((status = 200, description = "Saved", body = PipelineUpdated), (status = 400, description = "The definition is not valid", body = Problem, content_type = "application/problem+json"), (status = 404, description = "No such pipeline", body = Problem, content_type = "application/problem+json"))
)]
async fn put(State(app): State<Shared>, ctx: WsCtx, body: Bytes) -> Result<Json<PipelineUpdated>> {
    let id = ctx
        .params
        .get("id")
        .ok_or_else(|| Error::NotFound("not found".into()))?;
    let definition: Definition = body_json(&body)?;
    let entry = service::update(&app, &ctx, id, definition).await?;
    Ok(Json(PipelineUpdated {
        id: entry.id,
        name: entry.name,
    }))
}

#[utoipa::path(
    delete, path = "/api/v1/workspaces/{ws}/pipelines/{id}", operation_id = "pipelines_delete", tag = "pipelines", params(("ws" = String, Path), ("id" = String, Path)),
    summary = "Delete a pipeline and erase its Airflow history",
    description = "Needs MANAGE or MODIFY. Removes the pipeline definition, deletes its Airflow file, and erases its DAG run history in Airflow.",
    responses((status = 204, description = "Deleted"), (status = 404, description = "No such pipeline", body = Problem, content_type = "application/problem+json"))
)]
async fn delete(State(app): State<Shared>, ctx: WsCtx) -> Result<StatusCode> {
    let id = ctx
        .params
        .get("id")
        .ok_or_else(|| Error::NotFound("not found".into()))?;
    service::delete(&app, &ctx, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Airflow's operator, known by one key kept in the vault. It can ask for the steps of pipelines to run and how they went, and nothing else.
pub struct Operator;

impl FromRequestParts<Shared> for Operator {
    type Rejection = Error;

    async fn from_request_parts(parts: &mut Parts, app: &Shared) -> Result<Self> {
        let given = parts
            .headers
            .get(AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
            .ok_or(Error::Unauthorized)?;
        let key = app.airflow_step_key.as_deref().ok_or(Error::Unauthorized)?;
        if !constant_time_eq(given.as_bytes(), key.as_bytes()) {
            return Err(Error::Unauthorized);
        }
        Ok(Self)
    }
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0_u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StepRequest {
    pipeline: String,
    step: String,
    run_key: String,
    #[serde(default)]
    params: serde_json::Map<String, Value>,
}

async fn dispatch(State(app): State<Shared>, _op: Operator, body: Bytes) -> Result<Json<Value>> {
    let request: StepRequest = body_json(&body)?;
    let sent = service::dispatch(
        &app,
        &request.pipeline,
        &request.step,
        &request.run_key,
        &request.params,
    )
    .await?;
    Ok(Json(json!({"run_id": sent.run_id, "state": sent.state})))
}

async fn step_status(
    State(app): State<Shared>,
    _op: Operator,
    ctx: axum::extract::Path<String>,
) -> Result<Json<Value>> {
    Ok(Json(service::status(&app, &ctx.0).await?))
}

#[must_use]
pub fn routes() -> Routes {
    Routes::new()
        .get("/api/v1/workspaces/{ws}/pipelines/{id}", get)
        .put("/api/v1/workspaces/{ws}/pipelines/{id}", put)
        .delete("/api/v1/workspaces/{ws}/pipelines/{id}", delete)
        .post("/api/v1/airflow/steps", dispatch)
        .get("/api/v1/airflow/steps/{run_id}", step_status)
}

/// This area's part of the `OpenAPI` document.
#[derive(OpenApi)]
#[openapi(paths(get, put, delete), components(schemas(Problem)))]
pub struct Doc;
