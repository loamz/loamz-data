use axum::{
    Json,
    extract::{Query, State},
};
use serde::Deserialize;

use super::{
    model::{Direction, LineageGraph},
    service,
};
use crate::{
    governance::context::WsCtx,
    kernel::{
        error::{Error, Result},
        http::Routes,
        state::Shared,
    },
};

#[derive(Default, Deserialize)]
struct LineageQuery {
    direction: Option<Direction>,
    depth: Option<u32>,
}

fn id(c: &WsCtx) -> Result<String> {
    c.params
        .get("id")
        .cloned()
        .ok_or_else(|| Error::Internal("the route has no id".into()))
}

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
