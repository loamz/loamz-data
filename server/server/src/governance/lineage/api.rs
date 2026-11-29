use axum::{
    Json,
    extract::{Query, State},
};
use serde::Deserialize;
use utoipa::{IntoParams, OpenApi};

use super::{
    model::{Direction, LineageGraph},
    service,
};
use crate::{
    governance::context::WsCtx,
    kernel::{
        error::{Error, Result},
        http::Routes,
        openapi::{Problem, Signed},
        state::Shared,
    },
};

#[derive(Default, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
struct LineageQuery {
    /// Upstream, downstream, or both.
    direction: Option<Direction>,
    /// How many edges to follow from the starting securable.
    depth: Option<u32>,
}

fn id(c: &WsCtx) -> Result<String> {
    c.params
        .get("id")
        .cloned()
        .ok_or_else(|| Error::Internal("the route has no id".into()))
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/securables/{id}/lineage", operation_id = "lineage_get", tag = "lineage",
    params(("ws" = String, Path, description = "The workspace id."), ("id" = String, Path, description = "The securable id."), LineageQuery),
    summary = "Lineage graph of a securable",
    description = "Returns where a securable comes from and goes to. Nodes the caller may not BROWSE are omitted with their edges.",
    responses((status = 200, description = "Lineage graph", body = LineageGraph), Signed)
)]
async fn get_lineage(
    State(app): State<Shared>,
    c: WsCtx,
    Query(q): Query<LineageQuery>,
) -> Result<Json<LineageGraph>> {
    let graph = service::get(
        &app,
        &c.identity,
        &c.workspace.id,
        c.org(),
        &c.sides,
        &id(&c)?,
        q.direction.unwrap_or_default(),
        q.depth.unwrap_or(2),
    )
    .await?;
    Ok(Json(graph))
}

pub fn routes() -> Routes {
    Routes::new().get(
        "/api/v1/workspaces/{ws}/securables/{id}/lineage",
        get_lineage,
    )
}

/// This area's part of the `OpenAPI` document.
#[derive(OpenApi)]
#[openapi(paths(get_lineage), components(schemas(Problem, Direction)))]
pub struct Doc;
