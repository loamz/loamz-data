//! The routes of pipelines: reading and changing a definition (a person's), and the two Airflow's operator uses to run a step (its own key).

use axum::{
    Json,
    body::Bytes,
    extract::{FromRequestParts, State},
    http::{StatusCode, header::AUTHORIZATION, request::Parts},
};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{model::Definition, overview, service};
use crate::{
    governance::context::WsCtx,
    kernel::{
        error::{Error, Result},
        http::{Routes, json as body_json},
        state::Shared,
    },
};

async fn get(State(app): State<Shared>, ctx: WsCtx) -> Result<Json<Value>> {
    let id = ctx
        .params
        .get("id")
        .ok_or_else(|| Error::NotFound("not found".into()))?;
    let (entry, definition) = service::get(&app, &ctx, id).await?;
    let state = overview::state_of(&app, &ctx, id).await;
    Ok(Json(json!({
        "id": entry.id,
        "name": entry.name,
        "owner": entry.owner,
        "schedule": definition.schedule,
        "state": state,
        "paused": state == "paused",
        "definition": definition
    })))
}

async fn put(State(app): State<Shared>, ctx: WsCtx, body: Bytes) -> Result<Json<Value>> {
    let id = ctx
        .params
        .get("id")
        .ok_or_else(|| Error::NotFound("not found".into()))?;
    let definition: Definition = body_json(&body)?;
    let entry = service::update(&app, &ctx, id, definition).await?;
    Ok(Json(json!({"id": entry.id, "name": entry.name})))
}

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
