//! Function tool discovery and invocation.
use super::service;
use crate::{
    compute::{
        model::is_terminal,
        service::{self as compute, Ctx},
    },
    governance::context::WsCtx,
    kernel::{
        error::{Error, Result},
        http::{Routes, json as body_json},
        state::Shared,
    },
};
use axum::{
    Json,
    body::Bytes,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::time::Duration;

async fn list(State(app): State<Shared>, ctx: WsCtx) -> Result<Json<Value>> {
    Ok(Json(json!({"items": service::list(&app, &ctx).await?})))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Call {
    arguments: Value,
    wait_s: Option<u64>,
}

async fn call(State(app): State<Shared>, ctx: WsCtx, body: Bytes) -> Result<Response> {
    let request: Call = body_json(&body)?;
    let id = ctx
        .params
        .get("id")
        .ok_or_else(|| Error::NotFound("not found".into()))?;
    let run = service::submit(&app, &ctx, id, &request.arguments).await?;
    let c = Ctx {
        identity: &ctx.identity,
        workspace: &ctx.workspace,
        standing: ctx.standing,
        sides: &ctx.sides,
        schedule_task_id: None,
        pipeline_run: None,
        function_call: None,
    };
    let run = compute::wait(
        &app,
        &c,
        run,
        Duration::from_secs(request.wait_s.unwrap_or(30).min(60)),
    )
    .await?;
    if is_terminal(&run.state) {
        service::prepare(&app, &ctx, id, &request.arguments).await?;
        compute::require_detail(&app, &c, &run).await?;
    }
    let status = if is_terminal(&run.state) {
        StatusCode::OK
    } else {
        StatusCode::ACCEPTED
    };
    let result: Value = serde_json::from_str(&run.result).unwrap_or(Value::Null);
    Ok((
        status,
        Json(json!({"id": run.id, "state":run.state, "result":result, "error":run.error})),
    )
        .into_response())
}

#[must_use]
pub fn routes() -> Routes {
    Routes::new()
        .get("/api/v1/workspaces/{ws}/functions", list)
        .post("/api/v1/workspaces/{ws}/functions/{id}/call", call)
}
