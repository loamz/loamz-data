//! Function tool discovery and invocation.
use super::service::{self, FunctionTool};
use crate::{
    compute::{
        model::is_terminal,
        service::{self as compute, Ctx},
    },
    governance::context::WsCtx,
    kernel::{
        error::{Error, Result},
        http::{Routes, json as body_json},
        openapi::{Problem, Signed},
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
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::time::Duration;
use utoipa::{OpenApi, ToSchema};

#[derive(Serialize, ToSchema)]
struct FunctionTools {
    items: Vec<FunctionTool>,
}

#[derive(Serialize, ToSchema)]
struct FunctionCall {
    id: String,
    state: String,
    /// The function's JSON value, or the SQL result object.
    result: Value,
    error: String,
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/functions", operation_id = "functions_list", tag = "functions", params(("ws" = String, Path)),
    summary = "List callable functions",
    responses((status = 200, description = "Visible functions the caller may execute", body = FunctionTools), Signed)
)]
async fn list(State(app): State<Shared>, ctx: WsCtx) -> Result<Json<FunctionTools>> {
    Ok(Json(FunctionTools {
        items: service::list(&app, &ctx).await?,
    }))
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct Call {
    #[schema(value_type = std::collections::BTreeMap<String, Value>)]
    arguments: Value,
    wait_s: Option<u64>,
}

#[utoipa::path(
    post, path = "/api/v1/workspaces/{ws}/functions/{id}/call", operation_id = "functions_call", tag = "functions", params(("ws" = String, Path), ("id" = String, Path)), request_body = Call,
    summary = "Call a function as the caller",
    description = "Requires EXECUTE and the caller's own rights on every input. Arguments are limited to 64 KiB; at most eight calls per caller may be active.",
    responses((status = 200, description = "Finished function run", body = FunctionCall), (status = 202, description = "Function run is pending", body = FunctionCall), Signed)
)]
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
        Json(FunctionCall {
            id: run.id,
            state: run.state,
            result,
            error: run.error,
        }),
    )
        .into_response())
}

#[must_use]
pub fn routes() -> Routes {
    Routes::new()
        .get("/api/v1/workspaces/{ws}/functions", list)
        .post("/api/v1/workspaces/{ws}/functions/{id}/call", call)
}

/// This area's part of the `OpenAPI` document.
#[derive(OpenApi)]
#[openapi(paths(list, call), components(schemas(Problem)))]
pub struct Doc;
