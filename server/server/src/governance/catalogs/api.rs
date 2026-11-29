use axum::{
    Json,
    body::Bytes,
    extract::{Query, State},
    http::StatusCode,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use utoipa::{OpenApi, ToSchema};

use super::{
    model::{Draft, Kind, Metadata, Securable},
    policy::Policy,
    service,
};
use crate::{
    governance::{context::WsCtx, lifecycle::service as lifecycle},
    kernel::{
        error::{Error, Result},
        http::{Routes, json as body_json},
        openapi::Problem,
        state::Shared,
    },
};

#[derive(Serialize, ToSchema)]
#[serde(untagged)]
#[allow(dead_code)]
enum SecurableDefinition {
    Function(crate::compute::functions::model::Definition),
    Endpoint(crate::compute::serving::model::Definition),
    FeatureView(crate::compute::features::model::Definition),
    KnowledgeBase(crate::compute::knowledge::model::Definition),
    Pipeline(crate::compute::pipelines::model::Definition),
}

#[derive(Deserialize, ToSchema)]
struct CreateSecurable {
    kind: String,
    /// Required for securables with a definition. The kind selects its format.
    #[schema(value_type = Option<SecurableDefinition>)]
    definition: Option<serde_json::Value>,
    #[serde(default)]
    parent_id: String,
    name: String,
    #[serde(default)]
    classification: String,
    #[serde(default)]
    placement: String,
    #[serde(default)]
    consistency: String,
    /// A catalog only: the name of a storage location to keep its data in.
    #[serde(default)]
    location: Option<String>,
}

#[derive(Deserialize)]
struct Params {
    #[serde(default)]
    parent_id: String,
}

#[derive(Deserialize, ToSchema)]
struct Owner {
    owner: String,
}

#[derive(Deserialize, ToSchema)]
struct MetadataBody {
    #[schema(value_type = Option<String>, required = true, max_length = 2000)]
    description: Value,
    #[schema(max_items = 20)]
    tags: Vec<String>,
}

#[derive(Deserialize)]
struct SearchParams {
    q: Option<String>,
    kind: Option<String>,
    tag: Option<String>,
    owner: Option<String>,
    limit: Option<i64>,
}

#[derive(Serialize, ToSchema)]
struct CatalogEntry {
    id: String,
    kind: &'static str,
    parent_id: String,
    name: String,
    #[schema(required = true)]
    description: Option<String>,
    tags: Vec<String>,
    owner: String,
    classification: String,
    placement: String,
    consistency: String,
    created_ms: i64,
}

#[derive(Serialize, ToSchema)]
struct CatalogEntries {
    items: Vec<CatalogEntry>,
}

#[derive(Serialize, ToSchema)]
struct SearchEntry {
    #[serde(flatten)]
    entry: CatalogEntry,
    path: String,
}

#[derive(Serialize, ToSchema)]
struct SearchEntries {
    items: Vec<SearchEntry>,
}

#[derive(Serialize, ToSchema)]
struct DropTask {
    task_id: String,
}

#[derive(Serialize, ToSchema)]
struct AccessPolicy {
    row_filter: String,
    masks: std::collections::BTreeMap<String, String>,
}

fn view(s: &Securable) -> CatalogEntry {
    CatalogEntry {
        id: s.id.clone(),
        kind: s.kind.as_str(),
        parent_id: s.parent_id.clone(),
        name: s.name.clone(),
        description: s.description.clone(),
        tags: s.tags.clone(),
        owner: s.owner.clone(),
        classification: s.classification.clone(),
        placement: s.placement.clone(),
        consistency: s.consistency.clone(),
        created_ms: s.created_ms,
    }
}

fn id(c: &WsCtx) -> Result<String> {
    c.params
        .get("id")
        .cloned()
        .ok_or_else(|| Error::Internal("the route has no id".into()))
}

#[utoipa::path(
    post, path = "/api/v1/workspaces/{ws}/securables", operation_id = "catalogs_create", tag = "catalogs", params(("ws" = String, Path, description = "A workspace id.")), request_body = CreateSecurable,
    summary = "Create a catalog, schema, table, volume, view, function, serving endpoint, feature view or knowledge base. Needs the matching CREATE privilege on the parent (CREATE CATALOG on the metastore). The creator owns it.",
    responses((status = 201, description = "Created", body = CatalogEntry), (status = 400, description = "The request is not valid.", body = Problem, content_type = "application/problem+json"), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 403, description = "The caller lacks permission.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"), (status = 409, description = "The change conflicts with current state.", body = Problem, content_type = "application/problem+json"))
)]
async fn create(
    State(app): State<Shared>,
    c: WsCtx,
    body: Bytes,
) -> Result<(StatusCode, Json<CatalogEntry>)> {
    let req: CreateSecurable = body_json(&body)?;
    let kind = Kind::parse(&req.kind)
        .ok_or_else(|| Error::Invalid("kind must be a supported securable kind".into()))?;
    // An experiment, a model and a prompt exist in MLflow as well: they are made through the MLflow address, never here, so there is
    // never a catalog entry with nothing behind it.
    if matches!(
        kind,
        Kind::Experiment | Kind::Model | Kind::Prompt | Kind::Skill | Kind::McpServer
    ) {
        return Err(Error::Invalid(format!(
            "a {} is made with the MLflow client, at the workspace's MLflow address",
            kind.as_str()
        )));
    }
    let draft = Draft {
        kind,
        parent_id: req.parent_id,
        name: req.name,
        classification: req.classification,
        placement: req.placement,
        consistency: req.consistency,
        location: req.location.filter(|l| !l.is_empty()),
        table: None,
    };
    let made = if kind == Kind::KnowledgeBase {
        let value = req
            .definition
            .ok_or_else(|| Error::Invalid("a knowledge base needs a definition".into()))?;
        let definition = serde_json::from_value(value)
            .map_err(|e| Error::Invalid(format!("invalid knowledge base definition: {e}")))?;
        crate::compute::knowledge::service::create(&app, &c, draft, definition).await?
    } else if kind == Kind::Endpoint {
        let value = req
            .definition
            .ok_or_else(|| Error::Invalid("an endpoint needs a definition".into()))?;
        let definition = serde_json::from_value(value)
            .map_err(|_| Error::Invalid("invalid endpoint definition".into()))?;
        crate::compute::serving::service::create(&app, &c, draft, definition).await?
    } else if kind == Kind::FeatureView {
        let value = req
            .definition
            .ok_or_else(|| Error::Invalid("a feature view needs a definition".into()))?;
        let definition = serde_json::from_value(value)
            .map_err(|e| Error::Invalid(format!("invalid feature view definition: {e}")))?;
        crate::compute::features::service::create(&app, &c, draft, definition).await?
    } else if kind == Kind::Pipeline {
        let value = req
            .definition
            .ok_or_else(|| Error::Invalid("a pipeline needs a definition".into()))?;
        let definition = serde_json::from_value(value)
            .map_err(|e| Error::Invalid(format!("invalid pipeline definition: {e}")))?;
        crate::compute::pipelines::service::create(&app, &c, draft, definition).await?
    } else if kind == Kind::Function {
        let value = req
            .definition
            .ok_or_else(|| Error::Invalid("a function needs a definition".into()))?;
        let definition = serde_json::from_value(value)
            .map_err(|_| Error::Invalid("invalid function definition".into()))?;
        crate::compute::functions::service::create(&app, &c, draft, definition).await?
    } else {
        if req.definition.is_some() {
            return Err(Error::Invalid(
                "this securable kind does not have a definition".into(),
            ));
        }
        service::create(&app, &c.identity, &c.workspace.id, c.org(), &c.sides, draft).await?
    };
    Ok((StatusCode::CREATED, Json(view(&made))))
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/securables", operation_id = "catalogs_list", tag = "catalogs", params(("ws" = String, Path, description = "A workspace id."), ("parent_id" = Option<String>, Query, description = "Empty for catalogs.")),
    summary = "List what is directly inside a parent (the metastore when `parent_id` is empty) that the caller may see from this workspace.",
    responses((status = 200, description = "OK", body = CatalogEntries), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"))
)]
async fn list(
    State(app): State<Shared>,
    c: WsCtx,
    Query(p): Query<Params>,
) -> Result<Json<CatalogEntries>> {
    let items = service::list(
        &app,
        &c.identity,
        &c.workspace.id,
        c.org(),
        &c.sides,
        &p.parent_id,
    )
    .await?
    .iter()
    .map(view)
    .collect();
    Ok(Json(CatalogEntries { items }))
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/search", operation_id = "catalogs_search", tag = "catalogs", params(("ws" = String, Path, description = "A workspace id."), ("q" = Option<String>, Query, description = "Case-insensitive substring in name, description, tags or owner."), ("kind" = Option<String>, Query), ("tag" = Option<String>, Query, description = "Exact tag."), ("owner" = Option<String>, Query, description = "Exact principal."), ("limit" = Option<i64>, Query)),
    summary = "Search securables the caller may see in this workspace. Hidden entries never appear in results or paging metadata.",
    responses((status = 200, description = "Visible matches, sorted by name and id. No totals or paging hints are returned.", body = SearchEntries), (status = 400, description = "The request is not valid.", body = Problem, content_type = "application/problem+json"), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"))
)]
async fn search(
    State(app): State<Shared>,
    c: WsCtx,
    Query(p): Query<SearchParams>,
) -> Result<Json<SearchEntries>> {
    let items = service::search(
        &app,
        &c.workspace.id,
        c.org(),
        &c.sides,
        service::SearchRequest {
            q: p.q,
            kind: p.kind,
            tag: p.tag,
            owner: p.owner,
            limit: p.limit,
        },
    )
    .await?
    .into_iter()
    .map(|(entry, path)| SearchEntry {
        entry: view(&entry),
        path,
    })
    .collect();
    Ok(Json(SearchEntries { items }))
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/securables/{id}", operation_id = "catalogs_get", tag = "catalogs", params(("ws" = String, Path, description = "A workspace id."), ("id" = String, Path, description = "A securable id, or `metastore` where grants are concerned.")),
    summary = "One entry.",
    responses((status = 200, description = "OK", body = CatalogEntry), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"))
)]
async fn get(State(app): State<Shared>, c: WsCtx) -> Result<Json<CatalogEntry>> {
    Ok(Json(view(
        &service::get(
            &app,
            &c.identity,
            &c.workspace.id,
            c.org(),
            &c.sides,
            &id(&c)?,
        )
        .await?,
    )))
}

#[utoipa::path(
    put, path = "/api/v1/workspaces/{ws}/securables/{id}/metadata", operation_id = "catalogs_put_metadata", tag = "catalogs", params(("ws" = String, Path, description = "A workspace id."), ("id" = String, Path, description = "A securable id, or `metastore` where grants are concerned.")), request_body = MetadataBody,
    summary = "Replace a securable's description and tags. Needs MODIFY. Changes are audited.",
    responses((status = 204, description = "Done"), (status = 400, description = "The request is not valid.", body = Problem, content_type = "application/problem+json"), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 403, description = "The caller lacks permission.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"))
)]
async fn put_metadata(State(app): State<Shared>, c: WsCtx, body: Bytes) -> Result<StatusCode> {
    let req: MetadataBody = body_json(&body)?;
    let description = match req.description {
        Value::Null => None,
        Value::String(text) => Some(text),
        _ => {
            return Err(Error::Invalid(
                "description must be a string or null".into(),
            ));
        }
    };
    service::set_metadata(
        &app,
        &c.identity,
        &c.workspace.id,
        c.org(),
        &c.sides,
        &id(&c)?,
        Metadata {
            description,
            tags: req.tags,
        },
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Dropping is a task: the entry vanishes now, and the bytes go when the worker has finished and checked.
#[utoipa::path(
    delete, path = "/api/v1/workspaces/{ws}/securables/{id}", operation_id = "catalogs_drop_one", tag = "catalogs", params(("ws" = String, Path, description = "A workspace id."), ("id" = String, Path, description = "A securable id, or `metastore` where grants are concerned.")),
    summary = "Drop an entry and everything inside it. Needs MANAGE. The entry disappears at once; the bytes are removed by a durable task.",
    responses((status = 202, description = "A drop task was queued", body = DropTask), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 403, description = "The caller lacks permission.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"))
)]
async fn drop_one(State(app): State<Shared>, c: WsCtx) -> Result<(StatusCode, Json<DropTask>)> {
    let task = lifecycle::request_drop(
        &app,
        &c.identity,
        &c.workspace.id,
        c.org(),
        &c.sides,
        &id(&c)?,
    )
    .await?;
    Ok((StatusCode::ACCEPTED, Json(DropTask { task_id: task.id })))
}

#[utoipa::path(
    put, path = "/api/v1/workspaces/{ws}/securables/{id}/owner", operation_id = "catalogs_transfer", tag = "catalogs", params(("ws" = String, Path, description = "A workspace id."), ("id" = String, Path, description = "A securable id, or `metastore` where grants are concerned.")), request_body = Owner,
    summary = "Hand an entry to a new owner. Needs MANAGE.",
    responses((status = 204, description = "Done"), (status = 400, description = "The request is not valid.", body = Problem, content_type = "application/problem+json"), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 403, description = "The caller lacks permission.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"))
)]
async fn transfer(State(app): State<Shared>, c: WsCtx, body: Bytes) -> Result<StatusCode> {
    let req: Owner = body_json(&body)?;
    service::transfer(
        &app,
        &c.identity,
        &c.workspace.id,
        c.org(),
        &c.sides,
        &id(&c)?,
        &req.owner,
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, ToSchema)]
struct Rules {
    #[serde(default)]
    row_filter: String,
    #[serde(default)]
    masks: std::collections::BTreeMap<String, String>,
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/securables/{id}/policy", operation_id = "catalogs_get_policy", tag = "catalogs", params(("ws" = String, Path, description = "A workspace id."), ("id" = String, Path, description = "A securable id, or `metastore` where grants are concerned.")),
    summary = "The row filter and column masks of a table (empty when it has none). Needs MANAGE.",
    responses((status = 200, description = "{row_filter, masks}", body = AccessPolicy), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 403, description = "The caller lacks permission.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"))
)]
async fn get_policy(State(app): State<Shared>, c: WsCtx) -> Result<Json<AccessPolicy>> {
    let p = service::policy_of(
        &app,
        &c.identity,
        &c.workspace.id,
        c.org(),
        &c.sides,
        &id(&c)?,
    )
    .await?;
    Ok(Json(AccessPolicy {
        row_filter: p.row_filter,
        masks: p.masks,
    }))
}

#[utoipa::path(
    put, path = "/api/v1/workspaces/{ws}/securables/{id}/policy", operation_id = "catalogs_put_policy", tag = "catalogs", params(("ws" = String, Path, description = "A workspace id."), ("id" = String, Path, description = "A securable id, or `metastore` where grants are concerned.")), request_body = Rules,
    summary = "Set the rules of a table, replacing any before them; an empty body removes them. `row_filter` keeps only the rows where it is true; `masks` shows an expression in place of a column. A rule may use columns, values, a few plain functions, `current_principal()` and `in_group('name')`; anything else is refused. Whoever manages the table sees it whole; everyone else reads it only through SQL on Loamz compute, where the rules are applied (a job or an Iceberg client is refused). Needs MANAGE.",
    responses((status = 204, description = "Done"), (status = 400, description = "The request is not valid.", body = Problem, content_type = "application/problem+json"), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 403, description = "The caller lacks permission.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"))
)]
async fn put_policy(State(app): State<Shared>, c: WsCtx, body: Bytes) -> Result<StatusCode> {
    let req: Rules = body_json(&body)?;
    service::set_policy(
        &app,
        &c.identity,
        &c.workspace.id,
        c.org(),
        &c.sides,
        &id(&c)?,
        Policy {
            row_filter: req.row_filter,
            masks: req.masks,
        },
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[must_use]
pub fn routes() -> Routes {
    Routes::new()
        .post("/api/v1/workspaces/{ws}/securables", create)
        .get("/api/v1/workspaces/{ws}/securables", list)
        .get("/api/v1/workspaces/{ws}/search", search)
        .get("/api/v1/workspaces/{ws}/securables/{id}", get)
        .put(
            "/api/v1/workspaces/{ws}/securables/{id}/metadata",
            put_metadata,
        )
        .delete("/api/v1/workspaces/{ws}/securables/{id}", drop_one)
        .put("/api/v1/workspaces/{ws}/securables/{id}/owner", transfer)
        .get("/api/v1/workspaces/{ws}/securables/{id}/policy", get_policy)
        .put("/api/v1/workspaces/{ws}/securables/{id}/policy", put_policy)
}

/// This area's part of the `OpenAPI` document.
#[derive(OpenApi)]
#[openapi(
    paths(
        create,
        list,
        search,
        get,
        put_metadata,
        drop_one,
        transfer,
        get_policy,
        put_policy
    ),
    components(schemas(Problem))
)]
pub struct Doc;
