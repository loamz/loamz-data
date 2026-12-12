//! Endpoint definitions, status, and start and stop requests.

use axum::{
    Json,
    body::Bytes,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use utoipa::{OpenApi, ToSchema};

use super::{
    model::Definition,
    relay,
    service::{self, ServingEndpoint, ServingPower},
};
use crate::{
    compute::api::Agent,
    governance::context::WsCtx,
    kernel::{
        error::{Error, Result},
        http::{Routes, json as body_json},
        openapi::Problem,
        state::Shared,
    },
};

fn id(ctx: &WsCtx) -> Result<&str> {
    ctx.params
        .get("id")
        .map(String::as_str)
        .ok_or_else(|| Error::NotFound("not found".into()))
}

#[derive(Serialize, ToSchema)]
struct ServingEndpoints {
    items: Vec<ServingEndpoint>,
}

#[derive(Serialize, ToSchema)]
struct ServingLogs {
    lines: Vec<String>,
}

/// The JSON protocol of the model being served (for example, dataframe records or instances).
#[derive(ToSchema)]
#[allow(dead_code)]
struct ScoringPayload(Value);

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/serving/{id}", operation_id = "serving_get", tag = "serving",
    summary = "Read a serving endpoint definition and current state. Requires SELECT.",
    description = "last_request_ms is the latest call time. requests_24h and errors_24h cover the previous 24 hours. p50_ms and p95_ms are nearest-rank latencies over completed calls in that window. Time and latency fields are null when unavailable. served_version is the model version the current run loaded (an alias is fixed to one version at the run's first request for files), null until then.",
    responses((status = 200, description = "Endpoint id, name, definition and current state (stopped, starting, ready or failed)", body = ServingEndpoint), (status = 404, description = "Endpoint not found", body = Problem, content_type = "application/problem+json"))
)]
async fn get(State(app): State<Shared>, ctx: WsCtx) -> Result<Json<ServingEndpoint>> {
    Ok(Json(service::get(&app, &ctx, id(&ctx)?).await?))
}

#[utoipa::path(
    put, path = "/api/v1/workspaces/{ws}/serving/{id}", operation_id = "serving_put", tag = "serving", request_body = Definition,
    summary = "Replace a stopped serving endpoint definition. Requires MODIFY.",
    description = "Only the owner can change the model reference or environment.",
    responses((status = 204, description = "Definition replaced"), (status = 400, description = "Invalid definition", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Endpoint not found", body = Problem, content_type = "application/problem+json"))
)]
async fn put(State(app): State<Shared>, ctx: WsCtx, body: Bytes) -> Result<StatusCode> {
    service::update(&app, &ctx, id(&ctx)?, body_json(&body)?).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/serving", operation_id = "serving_list", tag = "serving",
    summary = "List endpoints the caller has SELECT on.",
    responses((status = 200, description = "Visible endpoints and their current state", body = ServingEndpoints))
)]
async fn list(State(app): State<Shared>, ctx: WsCtx) -> Result<Json<ServingEndpoints>> {
    Ok(Json(ServingEndpoints {
        items: service::list(&app, &ctx).await?,
    }))
}

#[utoipa::path(
    post, path = "/api/v1/workspaces/{ws}/serving/{id}/start", operation_id = "serving_start", tag = "serving",
    summary = "Start a serving run on workspace compute. Requires MODIFY.",
    responses((status = 200, description = "Endpoint id and current state", body = ServingPower), (status = 404, description = "Endpoint or model unavailable to the caller or owner", body = Problem, content_type = "application/problem+json"), (status = 409, description = "Endpoint is stopping or no eligible compute is available", body = Problem, content_type = "application/problem+json"), (status = 429, description = "Active run limit reached", body = Problem, content_type = "application/problem+json"))
)]
async fn start(State(app): State<Shared>, ctx: WsCtx) -> Result<Json<ServingPower>> {
    Ok(Json(service::start(&app, &ctx, id(&ctx)?).await?))
}

#[utoipa::path(
    post, path = "/api/v1/workspaces/{ws}/serving/{id}/stop", operation_id = "serving_stop", tag = "serving",
    summary = "Cancel the current serving run. Requires MODIFY.",
    responses((status = 200, description = "Endpoint id and current state", body = ServingPower), (status = 404, description = "Endpoint not found", body = Problem, content_type = "application/problem+json"))
)]
async fn stop(State(app): State<Shared>, ctx: WsCtx) -> Result<Json<ServingPower>> {
    Ok(Json(service::stop(&app, &ctx, id(&ctx)?).await?))
}

#[derive(Deserialize)]
struct LogsParams {
    tail: Option<usize>,
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/serving/{id}/logs", operation_id = "serving_logs", tag = "serving", params(("tail" = Option<i64>, Query, description = "Number of lines, capped at 200. Lines are returned oldest first.")),
    summary = "Read the tail of the current serve run's recorded stdout.",
    description = "Requires the endpoint owner to retain access to the run's model.",
    responses((status = 200, description = "The requested log lines, or an empty list when no stdout is available.", body = ServingLogs), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"))
)]
async fn logs(
    State(app): State<Shared>,
    ctx: WsCtx,
    Query(query): Query<LogsParams>,
) -> Result<Response> {
    let lines = service::logs(&app, &ctx, id(&ctx)?, query.tail.unwrap_or(200)).await?;
    Ok((
        [(header::CACHE_CONTROL, "no-store")],
        Json(ServingLogs { lines }),
    )
        .into_response())
}

#[utoipa::path(
    post, path = "/api/v1/workspaces/{ws}/serving/{id}/invocations", operation_id = "serving_invoke", tag = "serving", request_body = ScoringPayload,
    summary = "Score one request through a serving endpoint. Requires EXECUTE.",
    description = "Accepts a JSON object up to 4 MiB. Wakes a stopped endpoint as its owner and waits up to 60 seconds. Each endpoint admits eight calls at once.",
    responses((status = 200, description = "The model scoring result.", body = ScoringPayload), (status = 400, description = "The request is not valid.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"), (status = 413, description = "The request did not complete.", body = Problem, content_type = "application/problem+json"), (status = 429, description = "The request did not complete.", body = Problem, content_type = "application/problem+json"), (status = 503, description = "The service is not available.", body = Problem, content_type = "application/problem+json"), (status = 504, description = "The request did not complete.", body = Problem, content_type = "application/problem+json"))
)]
async fn invoke(
    State(app): State<Shared>,
    ctx: WsCtx,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response> {
    if !headers
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(relay::json_content_type)
    {
        return Err(Error::Invalid(
            "a scoring request needs Content-Type application/json".into(),
        ));
    }
    let (status, answer) = relay::invoke(&app, &ctx, id(&ctx)?, &body).await?;
    let status = StatusCode::from_u16(status)
        .map_err(|_| Error::Internal("invalid saved scoring response status".into()))?;
    Ok((
        status,
        [
            (header::CONTENT_TYPE, "application/json"),
            (header::CACHE_CONTROL, "no-store"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        answer,
    )
        .into_response())
}

#[derive(Deserialize)]
struct NextParams {
    wait_s: Option<u64>,
}

async fn next(
    State(app): State<Shared>,
    Agent(target): Agent,
    Path(run): Path<String>,
    Query(params): Query<NextParams>,
) -> Result<Response> {
    Ok(
        match relay::next(&app, &target, &run, params.wait_s.unwrap_or(20)).await? {
            Some(request) => ([(header::CACHE_CONTROL, "no-store")], Json(request)).into_response(),
            None => StatusCode::NO_CONTENT.into_response(),
        },
    )
}

async fn respond(
    State(app): State<Shared>,
    Agent(target): Agent,
    Path((run, request)): Path<(String, String)>,
    body: Bytes,
) -> Result<StatusCode> {
    let answer = serde_json::from_slice(&body)
        .map_err(|_| Error::Invalid("invalid scoring response".into()))?;
    relay::respond(&app, &target, &run, &request, answer).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[must_use]
pub fn routes() -> Routes {
    Routes::new()
        .get("/api/v1/workspaces/{ws}/serving", list)
        .get("/api/v1/workspaces/{ws}/serving/{id}", get)
        .put("/api/v1/workspaces/{ws}/serving/{id}", put)
        .get("/api/v1/workspaces/{ws}/serving/{id}/logs", logs)
        .post("/api/v1/workspaces/{ws}/serving/{id}/start", start)
        .post("/api/v1/workspaces/{ws}/serving/{id}/stop", stop)
        .post("/api/v1/workspaces/{ws}/serving/{id}/invocations", invoke)
        .post("/api/v1/agent/serve/{run}/next", next)
        .post("/api/v1/agent/serve/{run}/respond/{id}", respond)
}

/// This area's part of the `OpenAPI` document.
#[derive(OpenApi)]
#[openapi(
    paths(list, get, put, logs, start, stop, invoke),
    components(schemas(Problem))
)]
pub struct Doc;
