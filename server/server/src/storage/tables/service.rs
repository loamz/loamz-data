//! The Iceberg catalog: namespaces are schemas, tables are Iceberg tables. Every call finds the thing, asks IAM, then acts.
//!
//! The bytes of a table live in its own folder of the store. This service writes only the table's metadata files and moves its
//! pointer; the data and manifest files are written by the client with short-lived credentials limited to that folder.

use std::time::Duration;

use futures_util::StreamExt;
use loamz_lake::{grants::Credentials, location::Place};
use serde_json::{Value, json};

use super::{manifests, model, snapshot};
use crate::{
    governance::{
        audit::{model::Who, service as audit, service::Uow},
        catalogs::{
            model::{Draft, Kind, Securable, join_folder},
            service as catalogs,
        },
        iam::service as iam,
    },
    kernel::{
        authz::{Privilege, Target},
        error::{Error, Result},
        new_id, now_ms,
        state::App,
    },
    storage::volumes::service::Ask,
};

/// Metadata files stay small; one bigger than this is refused rather than read into memory.
const MAX_METADATA: u64 = 16 * 1024 * 1024;
/// The most manifests one profile will read.
const MAX_MANIFESTS: usize = 200;
/// How long vended credentials last for a person's client.
const CLIENT_TTL: Duration = Duration::from_mins(15);

fn nope() -> Error {
    Error::NotFound("not found".into())
}

/// The catalog by the name a client gives (its warehouse), if the caller may see it.
async fn catalog(app: &App, ask: &Ask<'_>, name: &str) -> Result<Securable> {
    let (entry, _) = catalogs::resolve(app, ask.workspace, ask.org, &[name.to_owned()])
        .await
        .map_err(|_| nope())?;
    catalogs::get(
        app,
        ask.identity,
        ask.workspace,
        ask.org,
        ask.sides,
        &entry.id,
    )
    .await
    .map_err(|_| nope())
}

async fn schema(app: &App, ask: &Ask<'_>, catalog_name: &str, name: &str) -> Result<Securable> {
    let cat = catalog(app, ask, catalog_name).await?;
    let (entry, _) = catalogs::resolve(
        app,
        ask.workspace,
        ask.org,
        &[catalog_name.to_owned(), name.to_owned()],
    )
    .await
    .map_err(|_| nope())?;
    if entry.kind != Kind::Schema || entry.parent_id != cat.id {
        return Err(nope());
    }
    catalogs::get(
        app,
        ask.identity,
        ask.workspace,
        ask.org,
        ask.sides,
        &entry.id,
    )
    .await
    .map_err(|_| nope())
}

async fn table(
    app: &App,
    ask: &Ask<'_>,
    catalog_name: &str,
    namespace: &str,
    name: &str,
) -> Result<(Securable, Target)> {
    let (entry, target) = catalogs::resolve(
        app,
        ask.workspace,
        ask.org,
        &[
            catalog_name.to_owned(),
            namespace.to_owned(),
            name.to_owned(),
        ],
    )
    .await
    .map_err(|_| nope())?;
    if entry.kind != Kind::Table {
        return Err(nope());
    }
    Ok((entry, target))
}

/// The schemas of a catalog that the caller may see.
///
/// # Errors
/// The catalog is not there for this caller.
pub async fn namespaces(app: &App, ask: &Ask<'_>, catalog_name: &str) -> Result<Vec<String>> {
    let cat = catalog(app, ask, catalog_name).await?;
    Ok(catalogs::list(
        app,
        ask.identity,
        ask.workspace,
        ask.org,
        ask.sides,
        &cat.id,
    )
    .await?
    .into_iter()
    .filter(|e| e.kind == Kind::Schema)
    .map(|e| e.name)
    .collect())
}

/// # Errors
/// Not allowed, or the name is taken or not valid.
pub async fn create_namespace(
    app: &App,
    ask: &Ask<'_>,
    catalog_name: &str,
    name: &str,
) -> Result<()> {
    let cat = catalog(app, ask, catalog_name).await?;
    catalogs::create(
        app,
        ask.identity,
        ask.workspace,
        ask.org,
        ask.sides,
        Draft {
            location: None,
            kind: Kind::Schema,
            parent_id: cat.id,
            name: name.to_owned(),
            classification: String::new(),
            placement: String::new(),
            consistency: String::new(),
            table: None,
        },
    )
    .await
    .map(|_| ())
}

/// # Errors
/// The namespace is not there for this caller.
pub async fn namespace_exists(
    app: &App,
    ask: &Ask<'_>,
    catalog_name: &str,
    name: &str,
) -> Result<()> {
    schema(app, ask, catalog_name, name).await.map(|_| ())
}

/// The tables of a schema that the caller may see.
///
/// # Errors
/// The namespace is not there for this caller.
pub async fn tables(
    app: &App,
    ask: &Ask<'_>,
    catalog_name: &str,
    namespace: &str,
) -> Result<Vec<String>> {
    let s = schema(app, ask, catalog_name, namespace).await?;
    Ok(
        catalogs::list(app, ask.identity, ask.workspace, ask.org, ask.sides, &s.id)
            .await?
            .into_iter()
            .filter(|e| e.kind == Kind::Table)
            .map(|e| e.name)
            .collect(),
    )
}

/// A metadata file's bytes. They are named by a unique id and never change, so each is read from the bucket once.
async fn read_bytes(app: &App, id: &str, rel: &str) -> Result<std::sync::Arc<Vec<u8>>> {
    let key = format!("{id}/{rel}");
    if let Some(hit) = app.metadata_cache.lock().ok().and_then(|c| c.get(&key)) {
        return Ok(hit);
    }
    let (mut stream, size) = app.places.open(id, rel).await?;
    if size > MAX_METADATA {
        return Err(Error::Internal("a metadata file is too large".into()));
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = stream.next().await {
        bytes.extend_from_slice(
            &chunk.map_err(|e| Error::Internal(format!("reading metadata: {e}")))?,
        );
    }
    let bytes = std::sync::Arc::new(bytes);
    if let Ok(mut c) = app.metadata_cache.lock() {
        c.put(key, bytes.clone());
    }
    Ok(bytes)
}

async fn read_metadata(app: &App, id: &str, rel: &str) -> Result<Value> {
    serde_json::from_slice(&read_bytes(app, id, rel).await?)
        .map_err(|e| Error::Internal(format!("a metadata file is not JSON: {e}")))
}

async fn write_metadata(app: &App, id: &str, rel: &str, meta: &Value) -> Result<()> {
    let bytes = serde_json::to_vec(meta).map_err(|e| Error::Internal(e.to_string()))?;
    let mut up = app.places.begin_put(id, rel, MAX_METADATA).await?;
    up.write(&bytes).await?;
    up.commit().await?;
    Ok(())
}

/// Points the table's version hint at its current metadata file, so any Iceberg reader can find the latest snapshot straight from
/// the bucket with no Loamz server. The commit is already durable, so a failure here is logged: the hint then names an older
/// snapshot, which is still a valid one, until the next commit.
async fn publish_hint(app: &App, id: &str, rel: &str) {
    let hint = model::version_hint(rel);
    let put = async {
        let mut up = app
            .places
            .begin_put(id, model::VERSION_HINT, MAX_METADATA)
            .await?;
        up.write(hint.as_bytes()).await?;
        up.commit().await
    };
    if let Err(e) = put.await {
        tracing::warn!(table = id, error = ?e, "could not write the table's version hint");
    }
}

/// What a client is given to read a table.
pub struct Loaded {
    pub id: String,
    pub metadata_location: String,
    pub metadata: Value,
    /// Short-lived credentials for the table's folder, if this storage can issue them; and whether they may write.
    pub credentials: Option<(Credentials, bool)>,
    /// Where the store is, for a client given credentials.
    pub place: Option<Place>,
}

/// Credentials for some folders, and where the store they are in is.
pub struct Vended {
    pub credentials: Credentials,
    /// None where the store is not a bucket (only a test's folder).
    pub place: Option<Place>,
}

/// The folder's real prefix in its bucket: what a door's grant is written in.
///
/// # Errors
/// The folder is on a storage location that cannot be reached.
pub async fn key_of(app: &App, folder: &str) -> Result<String> {
    Ok(app.places.spot(folder).await?.key)
}

/// Credentials for some tables' folders, for machines that read (or write) the data themselves. The folders must be in one store.
///
/// # Errors
/// The storage has no issuer, the folders are in more than one store, or the provider refused.
pub async fn vend(app: &App, folders: &[&str], write: bool, ttl: Duration) -> Result<Vended> {
    let mut spots = Vec::with_capacity(folders.len());
    for folder in folders {
        spots.push(app.places.spot(folder).await?);
    }
    let first = spots
        .first()
        .ok_or_else(|| Error::Invalid("there is nothing to give access to".into()))?;
    if spots.iter().any(|s| s.location != first.location) {
        return Err(Error::Invalid(
            "a run reads and writes in one storage location at a time".into(),
        ));
    }
    let unavailable =
        || Error::Unavailable("this storage cannot give other machines access to data".into());
    let issuer = first.issuer.clone().ok_or_else(unavailable)?;
    let place = first.place.clone();
    let mut rests: Vec<&str> = spots.iter().map(|s| s.rest.as_str()).collect();
    // The same folders and access, asked for again while the credentials still last nearly as long as wanted (within a minute): reuse
    // them. A run asks for its time limit plus five minutes, so reused credentials still outlast the run.
    rests.sort_unstable();
    let key = format!(
        "{}|{}|{write}",
        first.location.as_deref().unwrap_or_default(),
        rests.join(",")
    );
    let now = std::time::Instant::now();
    if let Ok(cache) = app.credential_cache.lock()
        && let Some((c, until)) = cache.get(&key)
        && until.saturating_duration_since(now) >= ttl.saturating_sub(Duration::from_mins(1))
    {
        return Ok(Vended {
            credentials: c.clone(),
            place,
        });
    }
    let fresh = issuer.issue(&rests, write, ttl).await?;
    if let Ok(mut cache) = app.credential_cache.lock() {
        // What the store honours is at least a minute and at most an hour; count on the least it can be.
        cache.retain(|_, (_, until)| *until > now);
        cache.insert(
            key,
            (
                fresh.clone(),
                now + ttl.clamp(Duration::from_mins(1), Duration::from_hours(1)),
            ),
        );
    }
    Ok(Vended {
        credentials: fresh,
        place,
    })
}

async fn vend_for_client(
    app: &App,
    id: &str,
    write: bool,
) -> Result<Option<((Credentials, bool), Option<Place>)>> {
    if app.places.spot(id).await?.issuer.is_none() {
        return Ok(None);
    }
    let v = vend(app, &[id], write, CLIENT_TTL).await?;
    Ok(Some(((v.credentials, write), v.place)))
}

/// Loads a table for a client: its metadata, and credentials for its folder. Needs `SELECT`; the credentials may write only if
/// the caller has `MODIFY` too.
///
/// # Errors
/// The table is not there for this caller, or not allowed.
pub async fn load(
    app: &App,
    ask: &Ask<'_>,
    catalog_name: &str,
    namespace: &str,
    name: &str,
) -> Result<Loaded> {
    let (entry, target) = table(app, ask, catalog_name, namespace, name).await?;
    iam::require(
        app,
        ask.identity,
        ask.org,
        ask.sides,
        Privilege::Select,
        &target,
    )
    .await?;
    // Credentials would hand over the raw files, round the table's rules: those are read through SQL on Loamz compute only.
    if catalogs::is_restricted(app, ask.identity, ask.org, ask.sides, &entry.id).await? {
        return Err(Error::Invalid(format!(
            "{} has row or column rules, so it can only be read with SQL run on Loamz",
            entry.name
        )));
    }
    let may_write = iam::may(
        app,
        ask.identity,
        ask.org,
        ask.sides,
        Privilege::Modify,
        &target,
    )
    .await?;
    let metadata = read_metadata(app, &entry.folder, &entry.metadata).await?;
    let (credentials, place) = vend_for_client(app, &entry.folder, may_write)
        .await?
        .map_or((None, None), |(c, p)| (Some(c), p));
    audit::record(
        app,
        ask.org,
        &Who::of(ask.identity),
        "table.load",
        &target.label,
        "ok",
    )
    .await?;
    Ok(Loaded {
        metadata_location: format!(
            "{}/{}",
            app.places.uri(&entry.folder).await?,
            entry.metadata
        ),
        id: entry.id,
        metadata,
        credentials,
        place,
    })
}

/// What a person asks for when making a table.
pub struct NewTable {
    pub name: String,
    pub schema: Value,
    pub spec: Option<Value>,
    pub order: Option<Value>,
    pub properties: Value,
    pub classification: String,
    /// The client will commit what makes the table in a second step: nothing is kept until then.
    pub stage: bool,
}

/// Makes a table: an Iceberg table with no data yet. Needs `CREATE TABLE` on the schema.
///
/// # Errors
/// Not allowed, the name is taken or not valid, or the schema is not valid.
pub async fn create(
    app: &App,
    ask: &Ask<'_>,
    catalog_name: &str,
    namespace: &str,
    new: NewTable,
) -> Result<Loaded> {
    let parent = schema(app, ask, catalog_name, namespace).await?;
    create_in(app, ask, parent, new).await
}

/// The same, into a schema found by its id (what the screens know).
///
/// # Errors
/// As [`create`]; and the id is not a schema this caller can see.
pub async fn create_under(
    app: &App,
    ask: &Ask<'_>,
    schema_id: &str,
    new: NewTable,
) -> Result<Loaded> {
    let parent = catalogs::get(
        app,
        ask.identity,
        ask.workspace,
        ask.org,
        ask.sides,
        schema_id,
    )
    .await?;
    if parent.kind != Kind::Schema {
        return Err(Error::Invalid("a table goes inside a schema".into()));
    }
    create_in(app, ask, parent, new).await
}

async fn create_in(app: &App, ask: &Ask<'_>, parent: Securable, new: NewTable) -> Result<Loaded> {
    let (_, target) = catalogs::target_in(app, ask.workspace, ask.org, &parent.id).await?;
    if target.is_read_only_system() {
        iam::require(
            app,
            ask.identity,
            ask.org,
            ask.sides,
            Privilege::CreateTable,
            &target,
        )
        .await?;
    }
    let id = new_id();
    // The table's folder is under its catalog's root, in the workspace's own prefix.
    let folder = join_folder(&parent.folder, &id);
    let location = app.places.uri(&folder).await?;
    let meta = model::new_metadata(
        &location,
        &new_id(),
        new.schema,
        new.spec,
        new.order,
        &new.properties,
        now_ms(),
    )
    .map_err(Error::Invalid)?;
    if new.stage {
        let (credentials, place) = vend_for_client(app, &folder, true)
            .await?
            .map_or((None, None), |(c, p)| (Some(c), p));
        return Ok(Loaded {
            metadata_location: String::new(),
            id,
            metadata: meta,
            credentials,
            place,
        });
    }
    let rel = model::next_metadata_path("", &new_id());
    write_metadata(app, &folder, &rel, &meta).await?;
    let made = catalogs::create(
        app,
        ask.identity,
        ask.workspace,
        ask.org,
        ask.sides,
        Draft {
            location: None,
            kind: Kind::Table,
            parent_id: parent.id,
            name: new.name,
            classification: new.classification,
            placement: String::new(),
            consistency: String::new(),
            table: Some((id.clone(), rel.clone())),
        },
    )
    .await;
    if let Err(e) = made {
        // Nothing points at the file; take it away so a refused name leaves nothing behind.
        let _ = app.places.remove_volume(&folder).await;
        return Err(e);
    }
    publish_hint(app, &folder, &rel).await;
    let (credentials, place) = vend_for_client(app, &folder, true)
        .await?
        .map_or((None, None), |(c, p)| (Some(c), p));
    Ok(Loaded {
        metadata_location: format!("{location}/{rel}"),
        id,
        metadata: meta,
        credentials,
        place,
    })
}

/// Commits a client's change: checks what it assumed, applies its updates, writes the next metadata file and moves the pointer.
/// Needs `MODIFY`. If another commit got there first the answer is a conflict and nothing changed; the client retries.
///
/// # Errors
/// Not allowed, the table changed, or the update is not supported.
pub async fn commit(
    app: &App,
    ask: &Ask<'_>,
    catalog_name: &str,
    namespace: &str,
    name: &str,
    requirements: &[Value],
    updates: &[Value],
) -> Result<(String, Value)> {
    if requirements.iter().any(|r| r["type"] == "assert-create") {
        return commit_new(app, ask, catalog_name, namespace, name, updates).await;
    }
    let (entry, target) = table(app, ask, catalog_name, namespace, name).await?;
    iam::require(
        app,
        ask.identity,
        ask.org,
        ask.sides,
        Privilege::Modify,
        &target,
    )
    .await?;
    let current = read_metadata(app, &entry.folder, &entry.metadata).await?;
    model::check_requirements(&current, requirements).map_err(Error::Conflict)?;
    let mut next = model::apply(&current, updates, now_ms()).map_err(Error::Invalid)?;
    model::log_previous(
        &mut next,
        &format!(
            "{}/{}",
            app.places.uri(&entry.folder).await?,
            entry.metadata
        ),
        current["last-updated-ms"].as_i64().unwrap_or(0),
    );
    let rel = model::next_metadata_path(&entry.metadata, &new_id());
    write_metadata(app, &entry.folder, &rel, &next).await?;
    let mut uow = Uow::begin(app).await?;
    if !catalogs::advance(&mut uow, ask.org, &entry.id, &entry.metadata, &rel).await? {
        drop(uow);
        let _ = app.places.delete(&entry.folder, &rel).await;
        return Err(Error::Conflict(
            "the table changed while this was committed".into(),
        ));
    }
    uow.audit(
        ask.org,
        &Who::of(ask.identity),
        "table.commit",
        &target.label,
        "ok",
    )
    .await?;
    uow.event(&crate::governance::audit::service::NewEvent {
        workspace_id: &entry.workspace_id,
        org_id: ask.org,
        kind: "table.committed",
        subject_type: "table",
        subject_id: &entry.id,
        subject_name: &target.label,
        actor: &ask.identity.subject,
        detail: "",
    })
    .await?;
    uow.commit().await?;
    publish_hint(app, &entry.folder, &rel).await;
    Ok((
        format!("{}/{rel}", app.places.uri(&entry.folder).await?),
        next,
    ))
}

/// The second step of making a table: it must not exist yet, and the updates are everything that makes it. Needs `CREATE TABLE`.
async fn commit_new(
    app: &App,
    ask: &Ask<'_>,
    catalog_name: &str,
    namespace: &str,
    name: &str,
    updates: &[Value],
) -> Result<(String, Value)> {
    let parent = schema(app, ask, catalog_name, namespace).await?;
    let (_, target) = catalogs::target_in(app, ask.workspace, ask.org, &parent.id).await?;
    if target.is_read_only_system() {
        iam::require(
            app,
            ask.identity,
            ask.org,
            ask.sides,
            Privilege::CreateTable,
            &target,
        )
        .await?;
    }
    if table(app, ask, catalog_name, namespace, name).await.is_ok() {
        return Err(Error::Conflict(format!("{name} already exists here")));
    }
    let meta = model::apply(&model::empty_metadata(), updates, now_ms()).map_err(Error::Invalid)?;
    model::check_schema(&meta["schemas"][0]).map_err(Error::Invalid)?;
    let root_uri = app.places.uri(&parent.folder).await?;
    let location = meta["location"].as_str().unwrap_or_default();
    let (folder, id) = model::folder_in_location(location, &root_uri, &parent.folder)
        .ok_or_else(|| Error::Invalid("the table's location is not one this server gave".into()))?;
    if catalogs::exists(app, ask.org, &id).await? {
        return Err(Error::Conflict("that location is already a table".into()));
    }
    let rel = model::next_metadata_path("", &new_id());
    write_metadata(app, &folder, &rel, &meta).await?;
    let made = catalogs::create(
        app,
        ask.identity,
        ask.workspace,
        ask.org,
        ask.sides,
        Draft {
            location: None,
            kind: Kind::Table,
            parent_id: parent.id,
            name: name.to_owned(),
            classification: String::new(),
            placement: String::new(),
            consistency: String::new(),
            table: Some((id.clone(), rel.clone())),
        },
    )
    .await;
    if let Err(e) = made {
        let _ = app.places.delete(&folder, &rel).await;
        return Err(e);
    }
    publish_hint(app, &folder, &rel).await;
    Ok((format!("{location}/{rel}"), meta))
}

#[derive(serde::Serialize, utoipa::ToSchema)]
pub struct TableSnapshot {
    pub id: String,
    #[schema(value_type = Option<i64>, required = true)]
    pub at_ms: Value,
    #[schema(value_type = Option<String>, required = true)]
    pub operation: Value,
    #[schema(value_type = Option<String>, required = true)]
    pub records: Value,
    #[schema(value_type = Option<String>, required = true)]
    pub files: Value,
}

#[derive(serde::Serialize, utoipa::ToSchema)]
pub struct TableDescription {
    pub format: &'static str,
    pub location: String,
    pub stats: model::TableStatistics,
    pub columns: Vec<model::TableColumn>,
    pub snapshots: Vec<TableSnapshot>,
    pub current_snapshot: String,
    #[schema(value_type = Option<std::collections::BTreeMap<String, String>>, required = true)]
    pub properties: Value,
}

#[derive(serde::Serialize, utoipa::ToSchema)]
pub struct TableProfile {
    pub records: i64,
    pub data_files: usize,
    pub columns: Vec<manifests::ColumnStat>,
}

/// # Errors
/// The table is not there for this caller.
pub async fn describe(app: &App, ask: &Ask<'_>, id: &str) -> Result<TableDescription> {
    let entry = catalogs::get(app, ask.identity, ask.workspace, ask.org, ask.sides, id).await?;
    if entry.kind != Kind::Table {
        return Err(nope());
    }
    let meta = read_metadata(app, &entry.folder, &entry.metadata).await?;
    let snapshots = meta["snapshots"]
        .as_array()
        .into_iter()
        .flatten()
        .rev()
        .take(50)
        .map(|s| TableSnapshot {
            id: s["snapshot-id"].to_string(),
            at_ms: s["timestamp-ms"].clone(),
            operation: s["summary"]["operation"].clone(),
            records: s["summary"]["total-records"].clone(),
            files: s["summary"]["total-data-files"].clone(),
        })
        .collect();
    Ok(TableDescription {
        format: "iceberg",
        location: app.places.uri(&entry.folder).await?,
        stats: model::table_stats(&meta),
        columns: model::columns(&meta),
        snapshots,
        current_snapshot: meta["current-snapshot-id"].to_string(),
        properties: meta["properties"].clone(),
    })
}

/// Where a table's current metadata is: for a machine that was given credentials to read the table itself.
///
/// # Errors
/// The table is gone.
pub async fn locate(app: &App, org: &str, id: &str) -> Result<(String, String, String)> {
    let (entry, _) = catalogs::target(app, org, id).await?;
    if entry.kind != Kind::Table {
        return Err(nope());
    }
    Ok((
        app.places.uri(&entry.folder).await?,
        entry.metadata,
        entry.folder,
    ))
}

/// Per-column counts and ranges of a table, from what its files recorded about themselves: no data is read and no compute is
/// used. Needs `SELECT`, because a range is a fact about the data.
///
/// # Errors
/// Not allowed, or the table's metadata cannot be read.
pub async fn column_stats(app: &App, ask: &Ask<'_>, id: &str) -> Result<TableProfile> {
    let (entry, target) = catalogs::target_in(app, ask.workspace, ask.org, id).await?;
    if entry.kind != Kind::Table {
        return Err(nope());
    }
    iam::require(
        app,
        ask.identity,
        ask.org,
        ask.sides,
        Privilege::Select,
        &target,
    )
    .await?;
    // A range is a fact about the data the rules may hide.
    if catalogs::is_restricted(app, ask.identity, ask.org, ask.sides, &entry.id).await? {
        return Err(Error::Invalid(
            "this table has row or column rules, so its value ranges are not shown".into(),
        ));
    }
    let meta = read_metadata(app, &entry.folder, &entry.metadata).await?;
    let current = &meta["current-snapshot-id"];
    let list = meta["snapshots"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|s| &s["snapshot-id"] == current)
        .and_then(|s| s["manifest-list"].as_str());
    let base = format!("{}/", app.places.uri(&entry.folder).await?);
    let rel = |path: &str| {
        path.strip_prefix(&base)
            .map(str::to_owned)
            .ok_or_else(|| Error::Internal("a manifest is outside the table's own folder".into()))
    };
    let mut files = Vec::new();
    if let Some(list) = list {
        let paths = manifests::manifest_paths(&read_bytes(app, &entry.folder, &rel(list)?).await?)
            .map_err(Error::Internal)?;
        if paths.len() > MAX_MANIFESTS {
            return Err(Error::Invalid(
                "this table has too many manifests to profile from its metadata".into(),
            ));
        }
        let reads = paths.iter().map(|path| async {
            let bytes = read_bytes(app, &entry.folder, &rel(path)?).await?;
            manifests::data_files(&bytes).map_err(Error::Internal)
        });
        for found in futures_util::future::join_all(reads).await {
            files.extend(found?);
        }
    }
    let schema = meta["schemas"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|s| s["schema-id"] == meta["current-schema-id"]);
    let columns: Vec<(i64, String, String)> = schema
        .and_then(|s| s["fields"].as_array())
        .into_iter()
        .flatten()
        .filter_map(|f| {
            Some((
                f["id"].as_i64()?,
                f["name"].as_str()?.to_owned(),
                f["type"].as_str()?.to_owned(),
            ))
        })
        .collect();
    Ok(TableProfile {
        records: files.iter().map(|f| f.records).sum(),
        data_files: files.len(),
        columns: manifests::combine(&files, &columns),
    })
}

/// Makes an empty Iceberg table in the workspace's activity catalog. This is never called from a user write route.
pub(crate) async fn create_managed(
    app: &App,
    identity: &crate::kernel::auth::Identity,
    parent: &Securable,
    name: &str,
    columns: &[(String, String, bool)],
) -> Result<Securable> {
    let (_, target) =
        catalogs::target_in(app, &parent.workspace_id, &parent.org_id, &parent.id).await?;
    if !target.is_read_only_system() || parent.kind != Kind::Schema {
        return Err(Error::Internal("invalid system table parent".into()));
    }
    let id = new_id();
    let folder = join_folder(&parent.folder, &id);
    let uri = app.places.uri(&folder).await?;
    let schema = model::schema_from_columns(columns).map_err(Error::Invalid)?;
    let meta = model::new_metadata(&uri, &id, schema, None, None, &json!({}), now_ms())
        .map_err(Error::Invalid)?;
    let rel = model::next_metadata_path("", &new_id());
    write_metadata(app, &folder, &rel, &meta).await?;
    let result = catalogs::create_system(
        app,
        identity,
        &parent.workspace_id,
        &parent.org_id,
        &parent.owner,
        Draft {
            kind: Kind::Table,
            parent_id: parent.id.clone(),
            name: name.into(),
            classification: String::new(),
            placement: String::new(),
            consistency: String::new(),
            location: None,
            table: Some((id, rel.clone())),
        },
    )
    .await;
    if result.is_ok() {
        publish_hint(app, &folder, &rel).await;
    } else {
        let _ = app.places.remove_volume(&folder).await;
    }
    result
}

async fn write_snapshot_file(app: &App, folder: &str, rel: &str, bytes: &[u8]) -> Result<()> {
    let mut upload = app.places.begin_put(folder, rel, MAX_METADATA).await?;
    upload.write(bytes).await?;
    upload.commit().await?;
    Ok(())
}

/// Stages new immutable objects. The caller advances the pointer and its export checkpoint together.
pub(crate) async fn stage_managed_append(
    app: &App,
    entry: &Securable,
    parquet: &[u8],
    rows: i64,
    now: i64,
) -> Result<String> {
    if entry.kind != Kind::Table || entry.owner != format!("system:{}", entry.workspace_id) {
        return Err(Error::Internal("not a system table".into()));
    }
    let previous = read_metadata(app, &entry.folder, &entry.metadata).await?;
    let location = app.places.uri(&entry.folder).await?;
    let seq = previous["last-sequence-number"].as_i64().unwrap_or(0) + 1;
    let parent = previous["current-snapshot-id"].as_i64().unwrap_or(-1);
    let snapshot = previous["snapshots"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|s| s["snapshot-id"] == parent);
    let prior = if let Some(path) = snapshot.and_then(|s| s["manifest-list"].as_str()) {
        let key = path
            .strip_prefix(&location)
            .and_then(|s| s.strip_prefix('/'))
            .ok_or_else(|| Error::Internal("invalid system manifest location".into()))?;
        Some(read_bytes(app, &entry.folder, key).await?)
    } else {
        None
    };
    let id = new_id();
    let data_file = format!("data/{id}.parquet");
    let manifest_file = format!("metadata/{id}-manifest.avro");
    let list_file = format!("metadata/{id}-list.avro");
    let size = i64::try_from(parquet.len()).map_err(|_| Error::TooLarge)?;
    let manifest = snapshot::manifest(
        &previous["schemas"][0],
        &format!("{location}/{data_file}"),
        seq,
        rows,
        size,
    )?;
    let list = snapshot::manifest_list(
        prior.as_deref().map(Vec::as_slice),
        &format!("{location}/{manifest_file}"),
        seq,
        parent,
        rows,
        i64::try_from(manifest.len()).map_err(|_| Error::TooLarge)?,
    )?;
    write_snapshot_file(app, &entry.folder, &data_file, parquet).await?;
    write_snapshot_file(app, &entry.folder, &manifest_file, &manifest).await?;
    write_snapshot_file(app, &entry.folder, &list_file, &list).await?;
    let previous_summary = snapshot.map(|s| &s["summary"]);
    let total = |key: &str| {
        previous_summary
            .and_then(|s| s[key].as_str())
            .and_then(|s| s.parse::<i64>().ok())
            .unwrap_or(0)
    };
    let mut next = json!({"snapshot-id":seq,"sequence-number":seq,"timestamp-ms":now,
        "manifest-list":format!("{location}/{list_file}"), "schema-id":0,
        "summary":{"operation":"append","added-data-files":"1","added-records":rows.to_string(),
            "added-files-size": size.to_string(), "total-records":(total("total-records") + rows).to_string(),
            "total-data-files":(total("total-data-files") + 1).to_string(),
            "total-files-size":(total("total-files-size") + size).to_string(),
            "total-delete-files":"0", "total-position-deletes":"0", "total-equality-deletes":"0"}});
    if parent > 0 {
        next["parent-snapshot-id"] = json!(parent);
    }
    let mut meta = model::apply(&previous, &[
        json!({"action":"add-snapshot","snapshot":next}),
        json!({"action":"set-snapshot-ref","ref-name":"main","snapshot-id":seq,"type":"branch"}),
    ], now).map_err(Error::Invalid)?;
    model::log_previous(
        &mut meta,
        &format!("{location}/{}", entry.metadata),
        previous["last-updated-ms"].as_i64().unwrap_or(0),
    );
    let rel = model::next_metadata_path(&entry.metadata, &id);
    write_metadata(app, &entry.folder, &rel, &meta).await?;
    Ok(rel)
}

pub(crate) async fn publish_managed_hint(app: &App, entry: &Securable, rel: &str) {
    publish_hint(app, &entry.folder, rel).await;
}

/// Deletes every object from the old system table, including prior snapshots and staged files.
/// The caller holds the same lock as the exporter and commits this new pointer with the erase.
pub(crate) async fn reset_managed(
    app: &App,
    folder: &str,
    id: &str,
    columns: &[(String, String, bool)],
) -> Result<String> {
    app.places.remove_volume(folder).await?;
    if app.places.exists(folder).await? {
        return Err(Error::Internal(
            "system snapshot files remain after erase".into(),
        ));
    }
    let uri = app.places.uri(folder).await?;
    let schema = model::schema_from_columns(columns).map_err(Error::Invalid)?;
    let meta = model::new_metadata(&uri, id, schema, None, None, &json!({}), now_ms())
        .map_err(Error::Invalid)?;
    let rel = model::next_metadata_path("", &new_id());
    write_metadata(app, folder, &rel, &meta).await?;
    Ok(rel)
}
