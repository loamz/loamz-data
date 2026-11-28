use axum::{
    Json,
    body::Bytes,
    extract::{Query, State},
    http::StatusCode,
};
use serde::Deserialize;
use serde_json::{Value, json};

use super::service::{self, SearchRequest};
use crate::{
    governance::context::WsCtx,
    kernel::{
        error::{Error, Result},
        http::{Routes, json as body_json},
        state::Shared,
    },
};

fn id(ctx: &WsCtx) -> Result<String> {
    ctx.params
        .get("id")
        .cloned()
        .ok_or_else(|| Error::Internal("the route has no id".into()))
}

async fn get(State(app): State<Shared>, ctx: WsCtx) -> Result<Json<Value>> {
    Ok(Json(service::get(&app, &ctx, &id(&ctx)?).await?))
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct IndexBody {
    /// Index every document again from scratch (after the embedding endpoint's model changed).
    #[serde(default)]
    rebuild: bool,
}

async fn index(
    State(app): State<Shared>,
    ctx: WsCtx,
    body: Bytes,
) -> Result<(StatusCode, Json<Value>)> {
    let req: IndexBody = if body.is_empty() {
        IndexBody::default()
    } else {
        body_json(&body)?
    };
    let run = service::index(&app, &ctx, &id(&ctx)?, req.rebuild).await?;
    Ok((
        StatusCode::ACCEPTED,
        Json(json!({"id": run.id, "state": run.state})),
    ))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[derive(Default)]
struct Filters {
    #[serde(default)]
    path_prefix: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SearchBody {
    query: String,
    #[serde(default = "auto")]
    strategy: String,
    #[serde(default = "default_k")]
    k: usize,
    #[serde(default)]
    filters: Filters,
}

fn auto() -> String {
    "auto".into()
}

const fn default_k() -> usize {
    8
}

async fn search(State(app): State<Shared>, ctx: WsCtx, body: Bytes) -> Result<Json<Value>> {
    let req: SearchBody = body_json(&body)?;
    let result = service::search(
        &app,
        &ctx,
        &id(&ctx)?,
        SearchRequest {
            query: req.query,
            strategy: req.strategy,
            k: req.k,
            path_prefix: req.filters.path_prefix,
        },
    )
    .await?;
    Ok(Json(result))
}

#[derive(Deserialize, Default)]
struct OutlineQuery {
    #[serde(default)]
    path: String,
}

async fn outline(
    State(app): State<Shared>,
    ctx: WsCtx,
    Query(query): Query<OutlineQuery>,
) -> Result<Json<Value>> {
    let items = service::outline(&app, &ctx, &id(&ctx)?, &query.path).await?;
    Ok(Json(json!({"items": items})))
}

#[derive(Deserialize)]
struct SectionQuery {
    path: String,
    node_id: String,
}

async fn section(
    State(app): State<Shared>,
    ctx: WsCtx,
    Query(query): Query<SectionQuery>,
) -> Result<Json<Value>> {
    let item = service::section(&app, &ctx, &id(&ctx)?, &query.path, &query.node_id).await?;
    Ok(Json(item))
}

#[must_use]
pub fn routes() -> Routes {
    Routes::new()
        .get("/api/v1/workspaces/{ws}/knowledge/{id}", get)
        .post("/api/v1/workspaces/{ws}/knowledge/{id}/index", index)
        .post("/api/v1/workspaces/{ws}/knowledge/{id}/search", search)
        .get("/api/v1/workspaces/{ws}/knowledge/{id}/outline", outline)
        .get("/api/v1/workspaces/{ws}/knowledge/{id}/section", section)
}
