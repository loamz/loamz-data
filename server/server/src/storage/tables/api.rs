//! The Iceberg REST catalog (`/api/v1/workspaces/{ws}/iceberg/v1/…`), used by `PyIceberg` and Polars, and the
//! calls the screens use. The "warehouse" a client names is a catalog, a "namespace" is a schema.

use std::collections::{BTreeMap, HashMap};

use axum::{
    Json,
    body::Bytes,
    extract::{Query, State},
    http::StatusCode,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use utoipa::{OpenApi, ToSchema};

use super::{
    model,
    service::{self, Loaded, NewTable, TableDescription, TableProfile},
};
use crate::{
    governance::context::{FileCtx, WsCtx},
    kernel::{
        error::{Catalog, Error, Result},
        http::{Routes, json as body_json},
        openapi::Problem,
        state::Shared,
    },
    storage::volumes::service::Ask,
};

type Out<T> = std::result::Result<T, Catalog>;

fn ask(c: &WsCtx) -> Ask<'_> {
    Ask {
        identity: &c.identity,
        workspace: &c.workspace.id,
        org: c.org(),
        sides: &c.sides,
    }
}

fn param(c: &WsCtx, name: &str) -> Result<String> {
    let v = c
        .params
        .get(name)
        .cloned()
        .ok_or_else(|| Error::Internal(format!("the route has no {name}")))?;
    // A multi-level namespace is joined with the unit separator; schemas here are one level.
    if v.contains('\u{1f}') {
        return Err(Error::NotFound("not found".into()));
    }
    Ok(v)
}

#[derive(Serialize, ToSchema)]
struct IcebergTable {
    #[serde(rename = "metadata-location", skip_serializing_if = "Option::is_none")]
    metadata_location: Option<String>,
    /// The Iceberg v2 metadata object.
    #[schema(value_type = BTreeMap<String, Value>)]
    metadata: Value,
    config: BTreeMap<String, String>,
}

#[derive(Serialize, ToSchema)]
struct IcebergCommit {
    #[serde(rename = "metadata-location")]
    metadata_location: String,
    /// The Iceberg v2 metadata object.
    #[schema(value_type = BTreeMap<String, Value>)]
    metadata: Value,
}

#[derive(Serialize, ToSchema)]
struct IcebergConfig {
    defaults: BTreeMap<String, String>,
    overrides: BTreeMap<String, String>,
}

#[derive(Serialize, ToSchema)]
struct Namespaces {
    namespaces: Vec<[String; 1]>,
}

#[derive(Serialize, ToSchema)]
struct IcebergNamespace {
    namespace: [String; 1],
    properties: BTreeMap<String, String>,
}

#[derive(Serialize, ToSchema)]
struct IcebergIdentifiers {
    identifiers: Vec<Identifier>,
}

#[derive(Serialize, ToSchema)]
struct TableCreated {
    id: String,
}

#[derive(ToSchema)]
#[allow(dead_code)]
struct IcebergError {
    error: IcebergErrorDetail,
}

#[derive(ToSchema)]
#[allow(dead_code)]
struct IcebergErrorDetail {
    message: String,
    r#type: String,
    code: u16,
}

fn loaded(l: Loaded) -> IcebergTable {
    let mut config = BTreeMap::new();
    if let (Some((c, _write)), Some(place)) = (l.credentials, l.place) {
        config.extend([
            ("s3.access-key-id".into(), c.key_id),
            ("s3.secret-access-key".into(), c.secret),
            ("s3.session-token".into(), c.session_token),
            ("s3.endpoint".into(), place.endpoint),
            ("s3.region".into(), place.region),
            ("s3.path-style-access".into(), "true".into()),
        ]);
    }
    IcebergTable {
        metadata_location: l.metadata_location,
        metadata: l.metadata,
        config,
    }
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/iceberg/v1/config", operation_id = "iceberg_config", tag = "iceberg", params(("ws" = String, Path), ("warehouse" = String, Query)),
    summary = "The Iceberg REST catalog's configuration. The warehouse is the name of a catalog.",
    responses((status = 200, description = "OK", body = IcebergConfig), (status = 401, description = "No valid token.", body = IcebergError), (status = 404, description = "Not found.", body = IcebergError))
)]
async fn config(
    FileCtx(c): FileCtx,
    Query(q): Query<HashMap<String, String>>,
) -> Out<Json<IcebergConfig>> {
    let _ = &c;
    let warehouse = q
        .get("warehouse")
        .filter(|w| !w.is_empty())
        .ok_or_else(|| Error::Invalid("name the catalog as the warehouse".into()))?;
    Ok(Json(IcebergConfig {
        defaults: BTreeMap::new(),
        overrides: BTreeMap::from([("prefix".into(), warehouse.clone())]),
    }))
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/iceberg/v1/{prefix}/namespaces", operation_id = "iceberg_list_namespaces", tag = "iceberg", params(("ws" = String, Path), ("prefix" = String, Path)),
    summary = "List the schemas of a catalog (Iceberg namespaces).",
    responses((status = 200, description = "OK", body = Namespaces), (status = 401, description = "No valid token.", body = IcebergError), (status = 404, description = "Not found.", body = IcebergError))
)]
async fn list_namespaces(State(app): State<Shared>, FileCtx(c): FileCtx) -> Out<Json<Namespaces>> {
    let names = service::namespaces(&app, &ask(&c), &param(&c, "prefix")?).await?;
    Ok(Json(Namespaces {
        namespaces: names.into_iter().map(|name| [name]).collect(),
    }))
}

#[derive(Deserialize, ToSchema)]
struct NewNamespace {
    namespace: Vec<String>,
}

#[utoipa::path(
    post, path = "/api/v1/workspaces/{ws}/iceberg/v1/{prefix}/namespaces", operation_id = "iceberg_create_namespace", tag = "iceberg", params(("ws" = String, Path), ("prefix" = String, Path)), request_body = NewNamespace,
    summary = "Create a schema. Needs CREATE SCHEMA.",
    responses((status = 200, description = "OK", body = IcebergNamespace), (status = 401, description = "No valid token.", body = IcebergError), (status = 404, description = "Not found.", body = IcebergError))
)]
async fn create_namespace(
    State(app): State<Shared>,
    FileCtx(c): FileCtx,
    body: Bytes,
) -> Out<Json<IcebergNamespace>> {
    let req: NewNamespace = body_json(&body)?;
    let [name] = req.namespace.as_slice() else {
        return Err(Error::Invalid("a namespace is one name".into()).into());
    };
    service::create_namespace(&app, &ask(&c), &param(&c, "prefix")?, name).await?;
    Ok(Json(IcebergNamespace {
        namespace: [name.clone()],
        properties: BTreeMap::new(),
    }))
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/iceberg/v1/{prefix}/namespaces/{ns}", operation_id = "iceberg_get_namespace", tag = "iceberg", params(("ws" = String, Path), ("prefix" = String, Path), ("ns" = String, Path)),
    summary = "Whether a schema is there for the caller.",
    responses((status = 200, description = "OK", body = IcebergNamespace), (status = 401, description = "No valid token.", body = IcebergError), (status = 404, description = "Not found.", body = IcebergError))
)]
async fn get_namespace(
    State(app): State<Shared>,
    FileCtx(c): FileCtx,
) -> Out<Json<IcebergNamespace>> {
    let (prefix, ns) = (param(&c, "prefix")?, param(&c, "ns")?);
    service::namespace_exists(&app, &ask(&c), &prefix, &ns).await?;
    Ok(Json(IcebergNamespace {
        namespace: [ns],
        properties: BTreeMap::new(),
    }))
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/iceberg/v1/{prefix}/namespaces/{ns}/tables", operation_id = "iceberg_list_tables", tag = "iceberg", params(("ws" = String, Path), ("prefix" = String, Path), ("ns" = String, Path)),
    summary = "List the tables of a schema.",
    responses((status = 200, description = "OK", body = IcebergIdentifiers), (status = 401, description = "No valid token.", body = IcebergError), (status = 404, description = "Not found.", body = IcebergError))
)]
async fn list_tables(
    State(app): State<Shared>,
    FileCtx(c): FileCtx,
) -> Out<Json<IcebergIdentifiers>> {
    let (prefix, ns) = (param(&c, "prefix")?, param(&c, "ns")?);
    let names = service::tables(&app, &ask(&c), &prefix, &ns).await?;
    let identifiers = names
        .into_iter()
        .map(|name| Identifier {
            name,
            namespace: vec![ns.clone()],
        })
        .collect();
    Ok(Json(IcebergIdentifiers { identifiers }))
}

#[derive(Deserialize, ToSchema)]
struct CreateTable {
    name: String,
    schema: Value,
    #[serde(rename = "partition-spec")]
    spec: Option<Value>,
    #[serde(rename = "write-order")]
    order: Option<Value>,
    #[serde(default)]
    properties: Value,
    #[serde(rename = "stage-create", default)]
    stage_create: bool,
}

#[utoipa::path(
    post, path = "/api/v1/workspaces/{ws}/iceberg/v1/{prefix}/namespaces/{ns}/tables", operation_id = "iceberg_create_table", tag = "iceberg", params(("ws" = String, Path), ("prefix" = String, Path), ("ns" = String, Path)), request_body = CreateTable,
    summary = "Create an Iceberg table, or stage one (stage-create) for a commit that completes it. Needs CREATE TABLE.",
    responses((status = 200, description = "OK", body = IcebergTable), (status = 401, description = "No valid token.", body = IcebergError), (status = 404, description = "Not found.", body = IcebergError))
)]
async fn create_table(
    State(app): State<Shared>,
    FileCtx(c): FileCtx,
    body: Bytes,
) -> Out<Json<IcebergTable>> {
    let req: CreateTable = body_json(&body)?;
    let made = service::create(
        &app,
        &ask(&c),
        &param(&c, "prefix")?,
        &param(&c, "ns")?,
        NewTable {
            name: req.name,
            schema: req.schema,
            spec: req.spec,
            order: req.order,
            properties: if req.properties.is_object() {
                req.properties
            } else {
                json!({})
            },
            classification: String::new(),
            stage: req.stage_create,
        },
    )
    .await?;
    Ok(Json(loaded(made)))
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/iceberg/v1/{prefix}/namespaces/{ns}/tables/{t}", operation_id = "iceberg_load_table", tag = "iceberg", params(("ws" = String, Path), ("prefix" = String, Path), ("ns" = String, Path), ("t" = String, Path)),
    summary = "Load a table, with its metadata and credentials for its folder only (read-only unless the caller has MODIFY). Needs SELECT.",
    responses((status = 200, description = "OK", body = IcebergTable), (status = 401, description = "No valid token.", body = IcebergError), (status = 404, description = "Not found.", body = IcebergError))
)]
async fn load_table(State(app): State<Shared>, FileCtx(c): FileCtx) -> Out<Json<IcebergTable>> {
    let l = service::load(
        &app,
        &ask(&c),
        &param(&c, "prefix")?,
        &param(&c, "ns")?,
        &param(&c, "t")?,
    )
    .await?;
    Ok(Json(loaded(l)))
}

#[derive(Deserialize, ToSchema)]
struct Commit {
    #[serde(default)]
    requirements: Vec<Value>,
    #[serde(default)]
    updates: Vec<Value>,
}

#[utoipa::path(
    post, path = "/api/v1/workspaces/{ws}/iceberg/v1/{prefix}/namespaces/{ns}/tables/{t}", operation_id = "iceberg_commit_table", tag = "iceberg", params(("ws" = String, Path), ("prefix" = String, Path), ("ns" = String, Path), ("t" = String, Path)), request_body = Commit,
    summary = "Commit a change to a table (or finish creating it). Needs MODIFY. A change made on an older version is a 409.",
    responses((status = 200, description = "OK", body = IcebergCommit), (status = 401, description = "No valid token.", body = IcebergError), (status = 404, description = "Not found.", body = IcebergError))
)]
async fn commit_table(
    State(app): State<Shared>,
    FileCtx(c): FileCtx,
    body: Bytes,
) -> Out<Json<IcebergCommit>> {
    let req: Commit = body_json(&body)?;
    let (location, metadata) = service::commit(
        &app,
        &ask(&c),
        &param(&c, "prefix")?,
        &param(&c, "ns")?,
        &param(&c, "t")?,
        &req.requirements,
        &req.updates,
    )
    .await?;
    Ok(Json(IcebergCommit {
        metadata_location: location,
        metadata,
    }))
}

#[derive(Deserialize, ToSchema)]
struct Change {
    identifier: Identifier,
    #[serde(default)]
    requirements: Vec<Value>,
    #[serde(default)]
    updates: Vec<Value>,
}

#[derive(Deserialize, Serialize, ToSchema)]
struct Identifier {
    namespace: Vec<String>,
    name: String,
}

#[derive(Deserialize, ToSchema)]
struct Transaction {
    #[serde(rename = "table-changes")]
    changes: Vec<Change>,
}

/// Several tables in one commit are not supported (they would need one atomic move across tables): one table, as clients send
/// for a single statement.
#[utoipa::path(
    post, path = "/api/v1/workspaces/{ws}/iceberg/v1/{prefix}/transactions/commit", operation_id = "iceberg_commit_transaction", tag = "iceberg", params(("ws" = String, Path), ("prefix" = String, Path)), request_body = Transaction,
    summary = "Commit one table's change, as Iceberg clients send it.",
    responses((status = 204, description = "OK"), (status = 401, description = "No valid token.", body = IcebergError), (status = 404, description = "Not found.", body = IcebergError))
)]
async fn commit_transaction(
    State(app): State<Shared>,
    FileCtx(c): FileCtx,
    body: Bytes,
) -> Out<StatusCode> {
    let req: Transaction = body_json(&body)?;
    let [change] = req.changes.as_slice() else {
        return Err(Error::Invalid("commit one table at a time".into()).into());
    };
    let [ns] = change.identifier.namespace.as_slice() else {
        return Err(Error::Invalid("a namespace is one name".into()).into());
    };
    service::commit(
        &app,
        &ask(&c),
        &param(&c, "prefix")?,
        ns,
        &change.identifier.name,
        &change.requirements,
        &change.updates,
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

// ---- what the screens use ---------------------------------------------------------------------------------------

#[derive(Deserialize, ToSchema)]
struct NewTableColumn {
    name: String,
    #[serde(rename = "type")]
    ty: String,
    #[serde(default)]
    required: bool,
}

#[derive(Deserialize, ToSchema)]
struct MakeTable {
    parent_id: String,
    name: String,
    columns: Vec<NewTableColumn>,
    #[serde(default)]
    classification: String,
}

#[utoipa::path(
    post, path = "/api/v1/workspaces/{ws}/tables", operation_id = "tables_make_table", tag = "tables", params(("ws" = String, Path)), request_body = MakeTable,
    summary = "Create an Iceberg table from a list of columns. Needs CREATE TABLE.",
    responses((status = 201, description = "OK", body = TableCreated), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"))
)]
async fn make_table(
    State(app): State<Shared>,
    c: WsCtx,
    body: Bytes,
) -> Result<(StatusCode, Json<TableCreated>)> {
    let req: MakeTable = body_json(&body)?;
    let columns: Vec<(String, String, bool)> = req
        .columns
        .into_iter()
        .map(|c| (c.name, c.ty, c.required))
        .collect();
    let schema = model::schema_from_columns(&columns).map_err(Error::Invalid)?;
    let made = service::create_under(
        &app,
        &ask(&c),
        &req.parent_id,
        NewTable {
            name: req.name,
            schema,
            spec: None,
            order: None,
            properties: json!({}),
            classification: req.classification,
            stage: false,
        },
    )
    .await?;
    Ok((StatusCode::CREATED, Json(TableCreated { id: made.id })))
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/tables/{id}/stats", operation_id = "tables_column_stats", tag = "tables", params(("ws" = String, Path), ("id" = String, Path)),
    summary = "Per-column counts, nulls and ranges from what the table's files recorded about themselves; no data is read and no compute is used. Needs SELECT.",
    responses((status = 200, description = "OK", body = TableProfile), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"))
)]
async fn column_stats(State(app): State<Shared>, c: WsCtx) -> Result<Json<TableProfile>> {
    Ok(Json(
        service::column_stats(&app, &ask(&c), &param(&c, "id")?).await?,
    ))
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/tables/{id}", operation_id = "tables_describe", tag = "tables", params(("ws" = String, Path), ("id" = String, Path)),
    summary = "A table's columns and snapshots. Needs only that the caller can see it.",
    responses((status = 200, description = "OK", body = TableDescription), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"))
)]
async fn describe(State(app): State<Shared>, c: WsCtx) -> Result<Json<TableDescription>> {
    Ok(Json(
        service::describe(&app, &ask(&c), &param(&c, "id")?).await?,
    ))
}

#[must_use]
pub fn routes() -> Routes {
    let base = "/api/v1/workspaces/{ws}/iceberg/v1";
    Routes::new()
        .get(&format!("{base}/config"), config)
        .get(&format!("{base}/{{prefix}}/namespaces"), list_namespaces)
        .post(&format!("{base}/{{prefix}}/namespaces"), create_namespace)
        .get(
            &format!("{base}/{{prefix}}/namespaces/{{ns}}"),
            get_namespace,
        )
        .get(
            &format!("{base}/{{prefix}}/namespaces/{{ns}}/tables"),
            list_tables,
        )
        .post(
            &format!("{base}/{{prefix}}/namespaces/{{ns}}/tables"),
            create_table,
        )
        .get(
            &format!("{base}/{{prefix}}/namespaces/{{ns}}/tables/{{t}}"),
            load_table,
        )
        .post(
            &format!("{base}/{{prefix}}/namespaces/{{ns}}/tables/{{t}}"),
            commit_table,
        )
        .post(
            &format!("{base}/{{prefix}}/transactions/commit"),
            commit_transaction,
        )
        .post("/api/v1/workspaces/{ws}/tables", make_table)
        .get("/api/v1/workspaces/{ws}/tables/{id}", describe)
        .get("/api/v1/workspaces/{ws}/tables/{id}/stats", column_stats)
}

/// This area's part of the `OpenAPI` document.
#[derive(OpenApi)]
#[openapi(
    paths(
        config,
        list_namespaces,
        create_namespace,
        get_namespace,
        list_tables,
        create_table,
        load_table,
        commit_table,
        commit_transaction,
        make_table,
        describe,
        column_stats
    ),
    components(schemas(Problem, IcebergError))
)]
pub struct Doc;
