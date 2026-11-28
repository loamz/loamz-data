//! HTTP endpoints for external connections and ingestion.

use axum::{
    Json,
    body::Bytes,
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use serde_json::json;

use super::{
    model::{IngestRequest, SaveConnectionRequest},
    service,
};
use crate::{
    compute::api::{ctx, run_view},
    governance::context::WsCtx,
    kernel::{
        error::{Error, Result},
        http::{Routes, json as body_json},
        state::Shared,
    },
};

fn param(c: &WsCtx, name: &str) -> Result<String> {
    c.params
        .get(name)
        .cloned()
        .ok_or_else(|| Error::Internal(format!("the route has no {name}")))
}

async fn list_connections(State(app): State<Shared>, c: WsCtx) -> Result<Response> {
    let items = service::list(&app, &c.identity, &c.sides, &c.workspace.id).await?;
    Ok(Json(json!({ "items": items })).into_response())
}

async fn get_connection(State(app): State<Shared>, c: WsCtx) -> Result<Response> {
    let name = param(&c, "name")?;
    let conn = service::get(&app, &c.identity, &c.workspace.id, &name).await?;
    Ok(Json(conn).into_response())
}

async fn create_connection(
    State(app): State<Shared>,
    c: WsCtx,
    body: Bytes,
) -> Result<(StatusCode, Response)> {
    let req: SaveConnectionRequest = body_json(&body)?;
    let conn = service::create(&app, &c.identity, &c.workspace.id, req).await?;
    Ok((StatusCode::CREATED, Json(conn).into_response()))
}

async fn update_connection(State(app): State<Shared>, c: WsCtx, body: Bytes) -> Result<Response> {
    let name = param(&c, "name")?;
    let req: SaveConnectionRequest = body_json(&body)?;
    let conn = service::update(&app, &c.identity, &c.workspace.id, &name, req).await?;
    Ok(Json(conn).into_response())
}

async fn delete_connection(State(app): State<Shared>, c: WsCtx) -> Result<StatusCode> {
    let name = param(&c, "name")?;
    service::delete(&app, &c.identity, &c.workspace.id, &name).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn list_grants(State(app): State<Shared>, c: WsCtx) -> Result<Response> {
    let name = param(&c, "name")?;
    let res = service::list_grants(&app, &c.identity, &c.sides, &c.workspace.id, &name).await?;
    Ok(Json(res).into_response())
}

#[derive(Deserialize)]
struct ChangeGrantBody {
    principal: String,
    #[serde(default = "default_grant")]
    grant: bool,
}

fn default_grant() -> bool {
    true
}

async fn change_grants(State(app): State<Shared>, c: WsCtx, body: Bytes) -> Result<StatusCode> {
    let name = param(&c, "name")?;
    let req: ChangeGrantBody = body_json(&body)?;
    service::change_grants(
        &app,
        &c.identity,
        &c.sides,
        &c.workspace.id,
        &name,
        &req.principal,
        req.grant,
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct TestQuery {
    wait_s: Option<u64>,
}

#[derive(Deserialize, Default)]
struct TestBody {
    #[serde(default)]
    target_compute: Option<String>,
}

async fn test_connection(
    State(app): State<Shared>,
    c: WsCtx,
    Query(q): Query<TestQuery>,
    body: Bytes,
) -> Result<Response> {
    let name = param(&c, "name")?;
    let req: TestBody = if body.is_empty() {
        TestBody::default()
    } else {
        body_json(&body)?
    };
    let k = ctx(&c);
    let result = service::test_connection(&app, &k, &name, req.target_compute, q.wait_s).await?;
    Ok(Json(result).into_response())
}

async fn ingest(
    State(app): State<Shared>,
    c: WsCtx,
    body: Bytes,
) -> Result<(StatusCode, Response)> {
    let req: IngestRequest = body_json(&body)?;
    let k = ctx(&c);
    let run = service::submit_ingest(&app, &k, req).await?;
    Ok((
        StatusCode::ACCEPTED,
        Json(run_view(&run, true)).into_response(),
    ))
}

#[must_use]
pub fn routes() -> Routes {
    Routes::new()
        .get("/api/v1/workspaces/{ws}/connections", list_connections)
        .post("/api/v1/workspaces/{ws}/connections", create_connection)
        .get("/api/v1/workspaces/{ws}/connections/{name}", get_connection)
        .put(
            "/api/v1/workspaces/{ws}/connections/{name}",
            update_connection,
        )
        .delete(
            "/api/v1/workspaces/{ws}/connections/{name}",
            delete_connection,
        )
        .get(
            "/api/v1/workspaces/{ws}/connections/{name}/grants",
            list_grants,
        )
        .put(
            "/api/v1/workspaces/{ws}/connections/{name}/grants",
            change_grants,
        )
        .post(
            "/api/v1/workspaces/{ws}/connections/{name}/test",
            test_connection,
        )
        .post("/api/v1/workspaces/{ws}/ingest", ingest)
}
