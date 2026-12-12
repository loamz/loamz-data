//! HTTP endpoints for external connections and ingestion.

use axum::{
    Json,
    body::Bytes,
    extract::{Query, State},
    http::StatusCode,
};
use serde::{Deserialize, Serialize};
use utoipa::{OpenApi, ToSchema};

use super::{
    model::{
        Connection, ConnectionGrants, ConnectionTestResult, IngestRequest, ListedConnection,
        SaveConnectionRequest,
    },
    service,
};
use crate::{
    compute::api::{RunView, ctx, run_view},
    governance::context::WsCtx,
    kernel::{
        error::{Error, Result},
        http::{Routes, json as body_json},
        openapi::Problem,
        state::Shared,
    },
};

fn param(c: &WsCtx, name: &str) -> Result<String> {
    c.params
        .get(name)
        .cloned()
        .ok_or_else(|| Error::Internal(format!("the route has no {name}")))
}

#[derive(Serialize, ToSchema)]
struct Connections {
    items: Vec<ListedConnection>,
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/connections", operation_id = "connections_list_connections", tag = "connections", params(("ws" = String, Path, description = "A workspace id.")),
    summary = "List external database connections in the workspace (admins see details without passwords; members see names and kinds).",
    responses((status = 200, description = "List of connections.", body = Connections))
)]
async fn list_connections(State(app): State<Shared>, c: WsCtx) -> Result<Json<Connections>> {
    let items = service::list(&app, &c.identity, &c.sides, &c.workspace.id).await?;
    Ok(Json(Connections { items }))
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/connections/{name}", operation_id = "connections_get_connection", tag = "connections", params(("ws" = String, Path, description = "A workspace id."), ("name" = String, Path)),
    summary = "Get an external database connection (admin only; never returns password).",
    responses((status = 200, description = "Connection record.", body = Connection), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"))
)]
async fn get_connection(State(app): State<Shared>, c: WsCtx) -> Result<Json<Connection>> {
    let name = param(&c, "name")?;
    let conn = service::get(&app, &c.identity, &c.workspace.id, &name).await?;
    Ok(Json(conn))
}

#[utoipa::path(
    post, path = "/api/v1/workspaces/{ws}/connections", operation_id = "connections_create_connection", tag = "connections", params(("ws" = String, Path, description = "A workspace id.")), request_body = SaveConnectionRequest,
    summary = "Create an external database connection (admin only). Stores the password in OpenBao by reference.",
    responses((status = 201, description = "Connection created.", body = Connection), (status = 400, description = "The request is not valid.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"), (status = 409, description = "The change conflicts with current state.", body = Problem, content_type = "application/problem+json"))
)]
async fn create_connection(
    State(app): State<Shared>,
    c: WsCtx,
    body: Bytes,
) -> Result<(StatusCode, Json<Connection>)> {
    let req: SaveConnectionRequest = body_json(&body)?;
    let conn = service::create(&app, &c.identity, &c.workspace.id, req).await?;
    Ok((StatusCode::CREATED, Json(conn)))
}

#[utoipa::path(
    put, path = "/api/v1/workspaces/{ws}/connections/{name}", operation_id = "connections_update_connection", tag = "connections", params(("ws" = String, Path, description = "A workspace id."), ("name" = String, Path)), request_body = SaveConnectionRequest,
    summary = "Update an external database connection or rotate its password (admin only).",
    responses((status = 200, description = "Connection updated.", body = Connection), (status = 400, description = "The request is not valid.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"))
)]
async fn update_connection(
    State(app): State<Shared>,
    c: WsCtx,
    body: Bytes,
) -> Result<Json<Connection>> {
    let name = param(&c, "name")?;
    let req: SaveConnectionRequest = body_json(&body)?;
    let conn = service::update(&app, &c.identity, &c.workspace.id, &name, req).await?;
    Ok(Json(conn))
}

#[utoipa::path(
    delete, path = "/api/v1/workspaces/{ws}/connections/{name}", operation_id = "connections_delete_connection", tag = "connections", params(("ws" = String, Path, description = "A workspace id."), ("name" = String, Path)),
    summary = "Delete an external database connection and its OpenBao secret (admin only).",
    responses((status = 204, description = "Connection deleted."), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"))
)]
async fn delete_connection(State(app): State<Shared>, c: WsCtx) -> Result<StatusCode> {
    let name = param(&c, "name")?;
    service::delete(&app, &c.identity, &c.workspace.id, &name).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/connections/{name}/grants", operation_id = "connections_list_grants", tag = "connections", params(("ws" = String, Path, description = "A workspace id."), ("name" = String, Path)),
    summary = "List USE_CONNECTION grants on a connection (admin only).",
    responses((status = 200, description = "List of grants.", body = ConnectionGrants), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"))
)]
async fn list_grants(State(app): State<Shared>, c: WsCtx) -> Result<Json<ConnectionGrants>> {
    let name = param(&c, "name")?;
    let res = service::list_grants(&app, &c.identity, &c.sides, &c.workspace.id, &name).await?;
    Ok(Json(res))
}

#[derive(Deserialize, ToSchema)]
struct ChangeGrantBody {
    principal: String,
    #[serde(default = "default_grant")]
    grant: bool,
}

fn default_grant() -> bool {
    true
}

#[utoipa::path(
    put, path = "/api/v1/workspaces/{ws}/connections/{name}/grants", operation_id = "connections_change_grants", tag = "connections", params(("ws" = String, Path, description = "A workspace id."), ("name" = String, Path)), request_body = ChangeGrantBody,
    summary = "Grant or revoke USE_CONNECTION on a connection for a principal (admin only).",
    responses((status = 204, description = "Grant updated."), (status = 400, description = "The request is not valid.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"))
)]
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

#[derive(Deserialize, Default, ToSchema)]
struct TestBody {
    #[serde(default)]
    target_compute: Option<String>,
}

#[utoipa::path(
    post, path = "/api/v1/workspaces/{ws}/connections/{name}/test", operation_id = "connections_test_connection", tag = "connections", params(("ws" = String, Path, description = "A workspace id."), ("name" = String, Path)), request_body = Option<TestBody>,
    summary = "Test an external database connection by running SELECT 1 through the runner's egress door (admin only).",
    responses((status = 200, description = "Test result with server version and discovered tables.", body = ConnectionTestResult), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"))
)]
async fn test_connection(
    State(app): State<Shared>,
    c: WsCtx,
    Query(q): Query<TestQuery>,
    body: Bytes,
) -> Result<Json<ConnectionTestResult>> {
    let name = param(&c, "name")?;
    let req: TestBody = if body.is_empty() {
        TestBody::default()
    } else {
        body_json(&body)?
    };
    let k = ctx(&c);
    let result = service::test_connection(&app, &k, &name, req.target_compute, q.wait_s).await?;
    Ok(Json(result))
}

#[utoipa::path(
    post, path = "/api/v1/workspaces/{ws}/ingest", operation_id = "connections_ingest", tag = "connections", params(("ws" = String, Path, description = "A workspace id.")), request_body = IngestRequest,
    summary = "Ingest tables or query results from an external connection into an Iceberg table using dlt. Answers 202 with the run.",
    responses((status = 202, description = "Ingestion run queued.", body = RunView), (status = 400, description = "The request is not valid.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"), (status = 409, description = "The change conflicts with current state.", body = Problem, content_type = "application/problem+json"))
)]
async fn ingest(
    State(app): State<Shared>,
    c: WsCtx,
    body: Bytes,
) -> Result<(StatusCode, Json<RunView>)> {
    let req: IngestRequest = body_json(&body)?;
    let k = ctx(&c);
    let run = service::submit_ingest(&app, &k, req).await?;
    Ok((StatusCode::ACCEPTED, Json(run_view(&run, true))))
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

/// This area's part of the `OpenAPI` document.
#[derive(OpenApi)]
#[openapi(
    paths(
        list_connections,
        create_connection,
        get_connection,
        update_connection,
        delete_connection,
        list_grants,
        change_grants,
        test_connection,
        ingest
    ),
    components(schemas(Problem))
)]
pub struct Doc;
