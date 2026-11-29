//! Feature views: list, read, change, materialize, join in time, and read online values.

use axum::{
    Json,
    body::Bytes,
    extract::State,
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use serde::Serialize;
use utoipa::{OpenApi, ToSchema};

use super::{
    model::Definition,
    service::{
        self, FeatureRun, FeatureView, HistoricalRequest, MaterializeRequest, OnlineRequest,
        OnlineValues,
    },
};
use crate::{
    compute::api::{RunView, run_view},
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
struct FeatureViews {
    items: Vec<FeatureView>,
}
#[derive(Serialize, ToSchema)]
struct FeatureRuns {
    items: Vec<FeatureRun>,
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/features", operation_id = "features_list", tag = "features",
    summary = "List the feature views the caller has SELECT on.",
    responses((status = 200, description = "Visible views: id, name, definition (the connection name only with MODIFY), last_materialized_ms", body = FeatureViews))
)]
async fn list(State(app): State<Shared>, ctx: WsCtx) -> Result<Json<FeatureViews>> {
    Ok(Json(FeatureViews {
        items: service::list(&app, &ctx).await?,
    }))
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/features/{id}", operation_id = "features_get", tag = "features",
    summary = "Read a feature view and how much its online store holds. Requires SELECT.",
    description = "store.state is none (not online), ready (entities and written_ms say what it holds) or unreachable.",
    responses((status = 200, description = "The view", body = FeatureView), (status = 404, description = "Not found", body = Problem, content_type = "application/problem+json"))
)]
async fn get(State(app): State<Shared>, ctx: WsCtx) -> Result<Json<FeatureView>> {
    Ok(Json(service::get(&app, &ctx, id(&ctx)?).await?))
}

#[utoipa::path(
    put, path = "/api/v1/workspaces/{ws}/features/{id}", operation_id = "features_put", tag = "features", request_body = Definition,
    summary = "Replace a feature view's definition. Requires MODIFY, and SELECT on the source table.",
    description = "Values already in the online store are removed when the keys, the connection or online change, so nothing stale is served.",
    responses((status = 204, description = "Definition replaced"), (status = 400, description = "Invalid definition", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found", body = Problem, content_type = "application/problem+json"))
)]
async fn put(State(app): State<Shared>, ctx: WsCtx, body: Bytes) -> Result<StatusCode> {
    let definition =
        body_json(&body).map_err(|_| Error::Invalid("invalid feature view definition".into()))?;
    service::update(&app, &ctx, id(&ctx)?, definition).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/features/{id}/runs", operation_id = "features_history", tag = "features",
    summary = "The jobs that materialized or read a feature view, newest first. Requires SELECT.",
    responses((status = 200, description = "run_id, op (materialize or historical), state, times and rows", body = FeatureRuns), (status = 404, description = "Not found", body = Problem, content_type = "application/problem+json"))
)]
async fn history(State(app): State<Shared>, ctx: WsCtx) -> Result<Json<FeatureRuns>> {
    Ok(Json(FeatureRuns {
        items: service::history(&app, &ctx, id(&ctx)?).await?,
    }))
}

#[utoipa::path(
    post, path = "/api/v1/workspaces/{ws}/features/{id}/materialize", operation_id = "features_materialize", tag = "features", request_body = Option<MaterializeRequest>,
    summary = "Write a view's newest values to its online store. Requires MODIFY on the view, SELECT on its source and USE_CONNECTION.",
    description = "Queues a job as the caller that Feast runs in a sandbox; it reads the source table and writes the connection's PostgreSQL database through the egress door. Checked again when the job is leased.",
    responses((status = 202, description = "The run", body = RunView), (status = 400, description = "The view is not online", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found", body = Problem, content_type = "application/problem+json"), (status = 503, description = "The online store cannot be reached", body = Problem, content_type = "application/problem+json"))
)]
async fn materialize(
    State(app): State<Shared>,
    ctx: WsCtx,
    body: Bytes,
) -> Result<(StatusCode, Json<RunView>)> {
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

#[utoipa::path(
    post, path = "/api/v1/workspaces/{ws}/features/historical", operation_id = "features_historical", tag = "features", request_body = HistoricalRequest,
    summary = "Join each row of a table to feature views as they were at the row's time (a point-in-time join).",
    description = "Queues a job as the caller that Feast runs in a sandbox and that creates the output table. Needs SELECT on the entity table, on every view and on every view's source table, and CREATE TABLE on the output's schema. No value that is later than a row's timestamp ever joins to it.",
    responses((status = 202, description = "The run", body = RunView), (status = 400, description = "The request is not valid.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "A table or view is not found", body = Problem, content_type = "application/problem+json"), (status = 409, description = "The output table exists", body = Problem, content_type = "application/problem+json"))
)]
async fn historical(
    State(app): State<Shared>,
    ctx: WsCtx,
    body: Bytes,
) -> Result<(StatusCode, Json<RunView>)> {
    let run = service::historical(&app, &ctx, body_json(&body)?).await?;
    Ok((StatusCode::ACCEPTED, Json(run_view(&run, false))))
}

#[utoipa::path(
    post, path = "/api/v1/workspaces/{ws}/features/online", operation_id = "features_online", tag = "features", request_body = OnlineRequest,
    summary = "Read the newest values of some entities from views' online stores. Requires SELECT on each view.",
    description = "Each answered row has the entity keys as given and one `<view>.<feature>` value per feature (null when nothing is stored, or the value is older than the view's ttl). Up to 8 views and 500 entities. 503 when a view has no online store.",
    responses((status = 200, description = "One row per entity", body = OnlineValues), (status = 400, description = "The request is not valid.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "A view is not found", body = Problem, content_type = "application/problem+json"), (status = 503, description = "The view has no online store", body = Problem, content_type = "application/problem+json"))
)]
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

/// This area's part of the `OpenAPI` document.
#[derive(OpenApi)]
#[openapi(
    paths(list, get, put, history, materialize, historical, online),
    components(schemas(Problem))
)]
pub struct Doc;
