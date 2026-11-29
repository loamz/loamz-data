use axum::{
    Json,
    body::Bytes,
    extract::{Query, State},
    http::StatusCode,
};
use serde::{Deserialize, Serialize};
use utoipa::{OpenApi, ToSchema};

use super::service::{self, KnowledgeBase, SearchRequest, SearchResult, Section};
use crate::{
    governance::context::WsCtx,
    kernel::{
        error::{Error, Result},
        http::{Routes, json as body_json},
        openapi::Problem,
        state::Shared,
    },
};

fn id(ctx: &WsCtx) -> Result<String> {
    ctx.params
        .get("id")
        .cloned()
        .ok_or_else(|| Error::Internal("the route has no id".into()))
}

#[derive(Serialize, ToSchema)]
struct KnowledgeIndexRun {
    id: String,
    state: String,
}

#[derive(Serialize, ToSchema)]
struct KnowledgeOutline {
    items: Vec<Section>,
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/knowledge/{id}", operation_id = "knowledge_get", tag = "knowledge", params(("ws" = String, Path), ("id" = String, Path)),
    summary = "Read a knowledge base and its index state",
    description = "Requires SELECT. Returns the description, the strategies, the state (not_indexed, indexing, ready, failed), document and chunk counts, when it was last indexed and its newest run. The full definition, with its sources, is returned only to a caller who may MODIFY the knowledge base. A definition has description, sources, strategies, refresh and embedding. `refresh` has a `mode` of `manual` (indexed when a person asks) or `on_change` (the server looks at the sources every 15 minutes, as the knowledge base's owner with the owner's current rights, and queues an index when a volume's files changed by content hash or a table got a new version; at most two such indexes an hour, and none while one is running). The answer also has `refresh.mode`, and for those who may MODIFY, `refresh.checked_ms` and `refresh.note` (why the last look did not index, empty when all is well). `last_run` has `automatic`, and `left_out_count` and `left_out` (the first 50 files the index did not take, each with its path and a plain reason such as not a kind of file that is read, protected by a password, no text to read, too large, or could not be read). A knowledge base is `ready` with those files named, never silently without them. Markdown, HTML, text, PDF and Word (.docx) files are read. The `embedding` field names a gateway endpoint of kind embedding and is required with (only with) a hybrid strategy; a graph strategy has kind graph and an `extractor` naming a chat endpoint. The endpoints must exist and be usable by the creator.",
    responses((status = 200, description = "Knowledge base metadata", body = KnowledgeBase), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"))
)]
async fn get(State(app): State<Shared>, ctx: WsCtx) -> Result<Json<KnowledgeBase>> {
    Ok(Json(service::get(&app, &ctx, &id(&ctx)?).await?))
}

#[derive(Deserialize, Default, ToSchema)]
#[serde(deny_unknown_fields)]
struct IndexBody {
    /// Index every document again from scratch (after the embedding endpoint's model changed).
    #[serde(default)]
    rebuild: bool,
}

#[utoipa::path(
    post, path = "/api/v1/workspaces/{ws}/knowledge/{id}/index", operation_id = "knowledge_index", tag = "knowledge", params(("ws" = String, Path), ("id" = String, Path)), request_body = Option<IndexBody>,
    summary = "Queue a knowledge-base index run",
    description = "Requires MODIFY on the knowledge base and current READ_VOLUME or SELECT on each source. The extraction job runs as the caller with only its declared inputs and writes JSONL output; the server embeds and persists it after success.",
    responses((status = 202, description = "The queued indexing run", body = KnowledgeIndexRun), (status = 400, description = "The request is not valid.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"))
)]
async fn index(
    State(app): State<Shared>,
    ctx: WsCtx,
    body: Bytes,
) -> Result<(StatusCode, Json<KnowledgeIndexRun>)> {
    let req: IndexBody = if body.is_empty() {
        IndexBody::default()
    } else {
        body_json(&body)?
    };
    let run = service::index(&app, &ctx, &id(&ctx)?, req.rebuild).await?;
    Ok((
        StatusCode::ACCEPTED,
        Json(KnowledgeIndexRun {
            id: run.id,
            state: run.state,
        }),
    ))
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[derive(Default)]
struct Filters {
    #[serde(default)]
    path_prefix: String,
}

#[derive(Deserialize, ToSchema)]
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

#[utoipa::path(
    post, path = "/api/v1/workspaces/{ws}/knowledge/{id}/search", operation_id = "knowledge_search", tag = "knowledge", params(("ws" = String, Path), ("id" = String, Path)), request_body = SearchBody,
    summary = "Search a knowledge base",
    description = "Requires SELECT on the knowledge base. Every result is filtered by current READ_VOLUME or SELECT on its source before scoring, ordering and limiting.",
    responses((status = 200, description = "Visible results and the search trace id", body = SearchResult), (status = 400, description = "The request is not valid.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"))
)]
async fn search(State(app): State<Shared>, ctx: WsCtx, body: Bytes) -> Result<Json<SearchResult>> {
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

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/knowledge/{id}/outline", operation_id = "knowledge_outline", tag = "knowledge", params(("ws" = String, Path), ("id" = String, Path), ("path" = Option<String>, Query)),
    summary = "List a knowledge base's visible outline",
    responses((status = 200, description = "Outline nodes whose sources are currently visible", body = KnowledgeOutline), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"))
)]
async fn outline(
    State(app): State<Shared>,
    ctx: WsCtx,
    Query(query): Query<OutlineQuery>,
) -> Result<Json<KnowledgeOutline>> {
    let items = service::outline(&app, &ctx, &id(&ctx)?, &query.path).await?;
    Ok(Json(KnowledgeOutline { items }))
}

#[derive(Deserialize)]
struct SectionQuery {
    path: String,
    node_id: String,
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/knowledge/{id}/section", operation_id = "knowledge_section", tag = "knowledge", params(("ws" = String, Path), ("id" = String, Path), ("path" = String, Query), ("node_id" = String, Query)),
    summary = "Read one section of a knowledge base",
    responses((status = 200, description = "The section", body = Section), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"))
)]
async fn section(
    State(app): State<Shared>,
    ctx: WsCtx,
    Query(query): Query<SectionQuery>,
) -> Result<Json<Section>> {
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

/// This area's part of the `OpenAPI` document.
#[derive(OpenApi)]
#[openapi(
    paths(get, index, search, outline, section),
    components(schemas(Problem))
)]
pub struct Doc;
