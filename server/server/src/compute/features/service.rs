//! Feature views: who may make, change, materialize and read them, and the server-written jobs that do the work.
//!
//! A view is a catalog object (`catalog.schema.name`) whose definition is data. Offline joins and materialization run as jobs the server
//! writes (`historical_job.py`, `materialize_job.py`) in the sandbox, as the person who asked, so what they read and write is checked
//! like any job's, at the request and again at the lease. The online values are read here, from the customer's own `PostgreSQL`.

use std::collections::{BTreeMap, HashMap};

use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::{
    model::{
        Definition, MAX_HISTORICAL_VIEWS, MAX_ONLINE_ENTITIES, MAX_ONLINE_VIEWS, Stored, answer,
        column_fits, entity_key, is_timestamp, parts, shown, stored_values_change, validate,
    },
    online, store,
};
use crate::{
    compute::{
        connections::{model::ServerLink, service as connections},
        model::{Run, mount_names},
        service::{self as compute, FeatureJob, JobRequest, hex_encode},
    },
    governance::{
        audit::{model::Who, service::Uow},
        catalogs::{
            model::{Draft, Kind, Securable},
            service as catalogs,
        },
        context::WsCtx,
        iam::service as iam,
    },
    kernel::{
        auth::Kind as IdentityKind,
        authz::{Privilege, Target},
        error::{Error, Result},
        now_ms,
        state::App,
    },
    storage::{tables::service as tables, volumes::service::Ask},
};

const MATERIALIZE_JOB: &str = include_str!("materialize_job.py");
const HISTORICAL_JOB: &str = include_str!("historical_job.py");

fn hidden(what: &str) -> Error {
    Error::NotFound(format!("no such {what}"))
}

/// Not allowed and not there are one answer.
fn unseen<T>(r: Result<T>, what: &str) -> Result<T> {
    r.map_err(|e| match e {
        Error::Denied(_) | Error::NotFound(_) => hidden(what),
        other => other,
    })
}

fn person_only(ctx: &WsCtx) -> Result<()> {
    if ctx.identity.kind != IdentityKind::Person || ctx.identity.actor.is_some() {
        return Err(hidden("feature view"));
    }
    Ok(())
}

/// A source table as the person sees it: the table, and its columns by name with their Iceberg type.
struct Source {
    entry: Securable,
    columns: BTreeMap<String, String>,
}

/// Looks up a table the person names, needing `SELECT` on it. Missing and refused are one answer; so is a table compute may not read.
async fn table_of(app: &App, ctx: &WsCtx, name: &str) -> Result<Source> {
    let path =
        parts(name).ok_or_else(|| Error::Invalid("name a table as catalog.schema.table".into()))?;
    let (entry, target) = unseen(
        catalogs::resolve(app, &ctx.workspace.id, ctx.org(), &path).await,
        "table",
    )?;
    if entry.kind != Kind::Table {
        return Err(hidden("table"));
    }
    unseen(
        iam::require(
            app,
            &ctx.identity,
            ctx.org(),
            &ctx.sides,
            Privilege::Select,
            &target,
        )
        .await,
        "table",
    )?;
    if entry.classification == "sealed" {
        return Err(Error::Invalid(
            "sealed data cannot be used by compute".into(),
        ));
    }
    if catalogs::is_restricted(app, &ctx.identity, ctx.org(), &ctx.sides, &entry.id).await? {
        return Err(Error::Invalid(format!(
            "{name} has row or column rules, so a job cannot read it"
        )));
    }
    let ask = Ask {
        identity: &ctx.identity,
        workspace: &ctx.workspace.id,
        org: ctx.org(),
        sides: &ctx.sides,
    };
    let described = tables::describe(app, &ask, &entry.id).await?;
    let columns = described
        .columns
        .into_iter()
        .filter_map(|c| Some((c.name.as_str()?.to_owned(), c.kind.as_str()?.to_owned())))
        .collect();
    Ok(Source { entry, columns })
}

/// The definition's columns must be there with types that fit.
fn check_columns(def: &Definition, source: &Source) -> Result<()> {
    let col = |name: &str| {
        source
            .columns
            .get(name)
            .ok_or_else(|| Error::Invalid(format!("{} has no column {name}", def.source)))
    };
    for e in &def.entities {
        if !column_fits(&e.kind, col(&e.key)?) {
            return Err(Error::Invalid(format!(
                "column {} is not a {}",
                e.key, e.kind
            )));
        }
    }
    if !is_timestamp(col(&def.timestamp)?) {
        return Err(Error::Invalid(format!(
            "column {} is not a timestamp",
            def.timestamp
        )));
    }
    for f in &def.features {
        if !column_fits(&f.kind, col(&f.name)?) {
            return Err(Error::Invalid(format!(
                "column {} is not a {}",
                f.name, f.kind
            )));
        }
    }
    Ok(())
}

/// The person needs `USE_CONNECTION` on the connection a view keeps its online values in.
async fn check_connection(app: &App, ctx: &WsCtx, def: &Definition) -> Result<()> {
    if let Some(name) = def.connection.as_deref() {
        connections::require_connections(
            app,
            &ctx.identity,
            &ctx.workspace.id,
            ctx.org(),
            &ctx.sides,
            &[name.to_owned()],
        )
        .await?;
    }
    Ok(())
}

pub async fn create(
    app: &App,
    ctx: &WsCtx,
    draft: Draft,
    definition: Definition,
) -> Result<Securable> {
    person_only(ctx)?;
    if draft.kind != Kind::FeatureView {
        return Err(Error::Invalid("expected a feature view".into()));
    }
    validate(&definition).map_err(Error::Invalid)?;
    let source = table_of(app, ctx, &definition.source).await?;
    check_columns(&definition, &source)?;
    check_connection(app, ctx, &definition).await?;
    catalogs::create_with(
        app,
        &ctx.identity,
        &ctx.workspace.id,
        ctx.org(),
        &ctx.sides,
        draft,
        move |tx, entry| Box::pin(async move { store::insert(tx, &entry.id, &definition).await }),
    )
    .await
}

/// A feature view the person has `privilege` on: anything else is not there.
async fn view(
    app: &App,
    ctx: &WsCtx,
    id: &str,
    privilege: Privilege,
) -> Result<(Securable, Target)> {
    let (entry, target) = unseen(
        catalogs::target_in(app, &ctx.workspace.id, ctx.org(), id).await,
        "feature view",
    )?;
    if entry.kind != Kind::FeatureView {
        return Err(hidden("feature view"));
    }
    unseen(
        iam::require(
            app,
            &ctx.identity,
            ctx.org(),
            &ctx.sides,
            privilege,
            &target,
        )
        .await,
        "feature view",
    )?;
    Ok((entry, target))
}

async fn can(app: &App, ctx: &WsCtx, privilege: Privilege, target: &Target) -> Result<bool> {
    iam::may(app, &ctx.identity, ctx.org(), &ctx.sides, privilege, target).await
}

#[derive(serde::Serialize, utoipa::ToSchema)]
pub struct FeatureView {
    id: String,
    name: String,
    parent_id: String,
    owner: String,
    definition: Definition,
    online: bool,
    can_modify: bool,
    #[schema(required = true)]
    last_materialized_ms: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    store: Option<OnlineStore>,
}

#[derive(serde::Serialize, utoipa::ToSchema)]
#[serde(tag = "state", rename_all = "lowercase")]
enum OnlineStore {
    None,
    Ready {
        entities: i64,
        #[schema(required = true)]
        written_ms: Option<i64>,
    },
    Unreachable,
}

#[derive(serde::Serialize, utoipa::ToSchema)]
pub struct FeatureRun {
    run_id: String,
    op: String,
    state: String,
    requested_by: String,
    created_ms: i64,
    started_ms: i64,
    finished_ms: i64,
    #[schema(required = true)]
    rows: Option<i64>,
}

#[derive(serde::Serialize, utoipa::ToSchema)]
pub struct OnlineValues {
    rows: Vec<Map<String, Value>>,
}

async fn summary(
    app: &App,
    ctx: &WsCtx,
    entry: &Securable,
    target: &Target,
) -> Result<FeatureView> {
    let def = store::get(app.db.pool(), &entry.id).await?;
    let modify = can(app, ctx, Privilege::Modify, target).await?;
    Ok(FeatureView {
        id: entry.id.clone(),
        name: catalogs::display_path(app, &entry.org_id, entry).await?,
        parent_id: entry.parent_id.clone(),
        owner: entry.owner.clone(),
        definition: shown(&def, modify),
        online: def.online,
        can_modify: modify,
        last_materialized_ms: store::last_materialized(app.db.pool(), &entry.id).await?,
        store: None,
    })
}

pub async fn list(app: &App, ctx: &WsCtx) -> Result<Vec<FeatureView>> {
    let mut out = Vec::new();
    for id in store::ids(app.db.pool(), &ctx.workspace.id).await? {
        let (entry, target) =
            match catalogs::target_in(app, &ctx.workspace.id, ctx.org(), &id).await {
                Ok(found) => found,
                Err(Error::NotFound(_)) => continue,
                Err(other) => return Err(other),
            };
        if can(app, ctx, Privilege::Select, &target).await? {
            out.push(summary(app, ctx, &entry, &target).await?);
        }
    }
    Ok(out)
}

/// One view, and how much the online store holds of it (when it has one and answers).
pub async fn get(app: &App, ctx: &WsCtx, id: &str) -> Result<FeatureView> {
    let (entry, target) = view(app, ctx, id, Privilege::Select).await?;
    let mut out = summary(app, ctx, &entry, &target).await?;
    let def = store::get(app.db.pool(), id).await?;
    out.store = Some(match def.connection.as_deref().filter(|_| def.online) {
        None => OnlineStore::None,
        Some(name) => match connections::server_link(app, &ctx.workspace.id, name).await {
            Ok(link) => match online::summary(&link, id).await {
                Ok((entities, at)) => OnlineStore::Ready {
                    entities,
                    written_ms: at,
                },
                Err(_) => OnlineStore::Unreachable,
            },
            Err(_) => OnlineStore::Unreachable,
        },
    });
    Ok(out)
}

pub async fn update(app: &App, ctx: &WsCtx, id: &str, definition: Definition) -> Result<()> {
    person_only(ctx)?;
    let (entry, _) = view(app, ctx, id, Privilege::Modify).await?;
    validate(&definition).map_err(Error::Invalid)?;
    let source = table_of(app, ctx, &definition.source).await?;
    check_columns(&definition, &source)?;
    let old = store::get(app.db.pool(), id).await?;
    if definition.connection != old.connection {
        check_connection(app, ctx, &definition).await?;
    }
    // Values that would be wrong under the new definition are removed before it is saved (running that again is harmless), so nothing
    // stale is ever served.
    if stored_values_change(&old, &definition) {
        purge(app, &ctx.workspace.id, &old, id).await?;
    }
    let mut uow = Uow::begin(app).await?;
    uow.audit(
        ctx.org(),
        &Who::of(&ctx.identity),
        "features.update",
        &format!("feature view {}", entry.id),
        "ok",
    )
    .await?;
    store::replace(&mut uow.tx, id, &definition).await?;
    uow.commit().await
}

/// Removes a view's values from its online store. Used when it changes, is dropped or its owner is erased.
async fn purge(app: &App, workspace: &str, def: &Definition, id: &str) -> Result<()> {
    let Some(name) = def.connection.as_deref().filter(|_| def.online) else {
        return Ok(());
    };
    match connections::server_link(app, workspace, name).await {
        Ok(link) => online::purge(&link, id).await,
        // The connection is gone: so is the way to reach what it held.
        Err(Error::NotFound(_)) => Ok(()),
        Err(other) => Err(other),
    }
}

/// Before a view is dropped or its owner erased: its online values go first, so the drop task retries until they are gone.
///
/// # Errors
/// The online store cannot be reached.
pub async fn forget(app: &App, id: &str) -> Result<()> {
    match store::placed(app.db.pool(), id).await? {
        Some((workspace, def)) => purge(app, &workspace, &def, id).await,
        None => Ok(()),
    }
}

/// The jobs that touched a view, newest first: what it did, how it went, how many rows.
pub async fn history(app: &App, ctx: &WsCtx, id: &str) -> Result<Vec<FeatureRun>> {
    view(app, ctx, id, Privilege::Select).await?;
    Ok(store::history(app.db.pool(), id, 50)
        .await?
        .into_iter()
        .map(|h| {
            let rows = h
                .stdout
                .lines()
                .rev()
                .find_map(|l| serde_json::from_str::<Value>(l.trim()).ok())
                .and_then(|v| v["rows"].as_i64());
            FeatureRun {
                run_id: h.run_id,
                op: h.op,
                state: h.state,
                requested_by: h.requested_by,
                created_ms: h.created_ms,
                started_ms: h.started_ms,
                finished_ms: h.finished_ms,
                rows,
            }
        })
        .collect())
}

#[derive(Deserialize, utoipa::ToSchema)]
pub struct MaterializeRequest {
    /// Values from this time (epoch milliseconds) on; none: from the start of the data.
    #[serde(default)]
    pub start_ms: Option<i64>,
    /// Values up to this time; none: now.
    #[serde(default)]
    pub end_ms: Option<i64>,
    #[serde(default)]
    pub target: Option<String>,
}

fn view_spec(def: &Definition, entry: &Securable, name: &str) -> Value {
    json!({
        "id": entry.id, "name": name.rsplit('.').next().unwrap_or(name), "entities": def.entities, "timestamp": def.timestamp,
        "features": def.features, "ttl_hours": def.ttl_hours,
    })
}

/// A refusal of the job (a table it may not use, no right to run jobs) reads as not found, as everywhere in the feature store.
async fn submit(app: &App, ctx: &WsCtx, job: JobRequest) -> Result<Run> {
    compute::submit_job(app, &crate::compute::api::ctx(ctx), job)
        .await
        .map_err(|e| match e {
            Error::Denied(_) => {
                Error::NotFound("not found, or you may not run this job here".into())
            }
            other => other,
        })
}

/// Asks for a view's current values to be written to its online store: a job Feast runs in the sandbox, as the person.
pub async fn materialize(app: &App, ctx: &WsCtx, id: &str, req: MaterializeRequest) -> Result<Run> {
    let (entry, _) = view(app, ctx, id, Privilege::Modify).await?;
    let def = store::get(app.db.pool(), id).await?;
    let connection = match (def.online, def.connection.as_deref()) {
        (true, Some(name)) => name.to_owned(),
        _ => {
            return Err(Error::Invalid(
                "this view is not online: it has no store to write".into(),
            ));
        }
    };
    if req.start_ms.zip(req.end_ms).is_some_and(|(a, b)| a >= b) {
        return Err(Error::Invalid("start_ms is before end_ms".into()));
    }
    let source = table_of(app, ctx, &def.source).await?;
    check_columns(&def, &source)?;
    check_connection(app, ctx, &def).await?;
    // The store's table is made now, by the server; the job only writes rows into it.
    let link = connections::server_link(app, &ctx.workspace.id, &connection).await?;
    online::prepare(&link).await?;
    let name = catalogs::display_path(app, ctx.org(), &entry).await?;
    let mount = mount_names(std::slice::from_ref(&source.entry.name));
    let spec = json!({
        "workspace": ctx.workspace.id, "connection": connection, "database": link.database, "username": link.username,
        "view": view_spec(&def, &entry, &name), "input": mount[0], "start_ms": req.start_ms, "end_ms": req.end_ms,
    });
    let job = JobRequest {
        title: format!("Materialize {name}"),
        script: MATERIALIZE_JOB.replace("__SPEC__", &hex_encode(spec.to_string().as_bytes())),
        file: None,
        inputs: vec![source.entry.id.clone()],
        reads: Vec::new(),
        python_path: Vec::new(),
        secrets: Vec::new(),
        connections: vec![connection],
        commit: None,
        output: String::new(),
        table_writes: Vec::new(),
        fetch: None,
        features: Some(FeatureJob {
            op: "materialize",
            views: vec![entry.id.clone()],
        }),
        target: req.target,
        memory_mb: Some(2048),
        cpu_millis: None,
        timeout_s: Some(900),
    };
    submit(app, ctx, job).await
}

#[derive(Deserialize, utoipa::ToSchema)]
pub struct HistoricalRequest {
    /// The table of who and when: one row per training example, with the entities' key columns and a timestamp.
    pub entity_table: String,
    /// The entity table's timestamp column.
    #[serde(default = "default_timestamp")]
    pub timestamp: String,
    pub views: Vec<String>,
    /// The table to make with each row's features as they were at its timestamp.
    pub output: String,
    #[serde(default)]
    pub target: Option<String>,
}

fn default_timestamp() -> String {
    "event_timestamp".into()
}

/// The result is a new table in a schema the person may create tables in. Only they are told that the name is taken.
async fn output_is_new(app: &App, ctx: &WsCtx, output: &str) -> Result<()> {
    let [catalog, schema, table] = parts(output)
        .ok_or_else(|| Error::Invalid("name the output table as catalog.schema.table".into()))?;
    let (_, target) = unseen(
        catalogs::resolve(
            app,
            &ctx.workspace.id,
            ctx.org(),
            &[catalog.clone(), schema.clone()],
        )
        .await,
        "schema",
    )?;
    unseen(
        iam::require(
            app,
            &ctx.identity,
            ctx.org(),
            &ctx.sides,
            Privilege::CreateTable,
            &target,
        )
        .await,
        "schema",
    )?;
    if catalogs::resolve(app, &ctx.workspace.id, ctx.org(), &[catalog, schema, table])
        .await
        .is_ok()
    {
        return Err(Error::Conflict(format!(
            "{output} already exists: name a table to make"
        )));
    }
    Ok(())
}

/// Asks for a point-in-time join: for each row of the entity table, each view's values as they were at that row's timestamp and no later.
#[allow(clippy::too_many_lines)]
pub async fn historical(app: &App, ctx: &WsCtx, req: HistoricalRequest) -> Result<Run> {
    if req.views.is_empty() || req.views.len() > MAX_HISTORICAL_VIEWS {
        return Err(Error::Invalid(format!(
            "name between 1 and {MAX_HISTORICAL_VIEWS} views"
        )));
    }
    if !super::model::valid_column(&req.timestamp) {
        return Err(Error::Invalid("the timestamp is a column name".into()));
    }
    if parts(&req.output).is_none() {
        return Err(Error::Invalid(
            "name the output table as catalog.schema.table".into(),
        ));
    }
    let entity_table = table_of(app, ctx, &req.entity_table).await?;
    if !entity_table
        .columns
        .get(&req.timestamp)
        .is_some_and(|t| is_timestamp(t))
    {
        return Err(Error::Invalid(format!(
            "{} has no timestamp column {}",
            req.entity_table, req.timestamp
        )));
    }
    let mut inputs = vec![entity_table.entry.clone()];
    let mut views = Vec::new();
    let mut view_ids = Vec::new();
    for name in &req.views {
        let path = parts(name)
            .ok_or_else(|| Error::Invalid("name a view as catalog.schema.name".into()))?;
        let (entry, target) = unseen(
            catalogs::resolve(app, &ctx.workspace.id, ctx.org(), &path).await,
            "feature view",
        )?;
        if entry.kind != Kind::FeatureView {
            return Err(hidden("feature view"));
        }
        unseen(
            iam::require(
                app,
                &ctx.identity,
                ctx.org(),
                &ctx.sides,
                Privilege::Select,
                &target,
            )
            .await,
            "feature view",
        )?;
        if view_ids.contains(&entry.id) {
            return Err(Error::Invalid("a view is named once".into()));
        }
        let def = store::get(app.db.pool(), &entry.id).await?;
        let source = table_of(app, ctx, &def.source).await?;
        check_columns(&def, &source)?;
        let short = name.rsplit('.').next().unwrap_or(name);
        if views.iter().any(
            |(_, _, _, other): &(Securable, Definition, String, String)| {
                other.rsplit('.').next() == Some(short)
            },
        ) {
            return Err(Error::Invalid(format!(
                "two views are called {short}: their columns in the result would clash"
            )));
        }
        if let Some(taken) = def
            .features
            .iter()
            .map(|f| format!("{short}__{}", f.name))
            .find(|c| entity_table.columns.contains_key(c))
        {
            return Err(Error::Invalid(format!(
                "{} already has a column {taken}",
                req.entity_table
            )));
        }
        if def.entities.iter().any(|e| {
            views.iter().any(
                |(_, other, _, _): &(Securable, Definition, String, String)| {
                    other
                        .entities
                        .iter()
                        .any(|o| o.key == e.key && o.kind != e.kind)
                },
            )
        }) {
            return Err(Error::Invalid(
                "these views give one key two types, so they cannot be joined together".into(),
            ));
        }
        for e in &def.entities {
            if !entity_table
                .columns
                .get(&e.key)
                .is_some_and(|t| column_fits(&e.kind, t))
            {
                return Err(Error::Invalid(format!(
                    "{} has no {} column {}",
                    req.entity_table, e.kind, e.key
                )));
            }
        }
        if !inputs.iter().any(|i| i.id == source.entry.id) {
            inputs.push(source.entry.clone());
        }
        views.push((entry.clone(), def, source.entry.id.clone(), name.clone()));
        view_ids.push(entry.id);
    }
    if inputs.len() > 12 {
        return Err(Error::Invalid("these views read too many tables".into()));
    }
    output_is_new(app, ctx, &req.output).await?;
    let names: Vec<String> = inputs.iter().map(|i| i.name.clone()).collect();
    let mounts = mount_names(&names);
    let mount_of = |id: &str| {
        inputs
            .iter()
            .position(|i| i.id == id)
            .map(|at| mounts[at].clone())
            .unwrap_or_default()
    };
    let spec = json!({
        "workspace": ctx.workspace.id, "output": req.output,
        "entities": {"input": mounts[0], "timestamp": req.timestamp},
        "views": views.iter().map(|(entry, def, source_id, name)| {
            let mut v = view_spec(def, entry, name);
            v["input"] = json!(mount_of(source_id));
            v
        }).collect::<Vec<_>>(),
    });
    let job = JobRequest {
        title: format!("Point-in-time join into {}", req.output),
        script: HISTORICAL_JOB.replace("__SPEC__", &hex_encode(spec.to_string().as_bytes())),
        file: None,
        inputs: inputs.iter().map(|i| i.id.clone()).collect(),
        reads: Vec::new(),
        python_path: Vec::new(),
        secrets: Vec::new(),
        connections: Vec::new(),
        commit: None,
        output: String::new(),
        table_writes: vec![req.output.clone()],
        fetch: None,
        features: Some(FeatureJob {
            op: "historical",
            views: view_ids,
        }),
        target: req.target,
        memory_mb: Some(2048),
        cpu_millis: None,
        timeout_s: Some(900),
    };
    submit(app, ctx, job).await
}

#[derive(Deserialize, utoipa::ToSchema)]
pub struct OnlineRequest {
    pub views: Vec<String>,
    pub entities: Vec<Map<String, Value>>,
}

/// The newest stored values of some entities, from the online stores of the views named. Needs `SELECT` on each view; a view the person may
/// not see is not there. The connection is the view's own, used by the server for this one purpose: it was checked when the view was made.
pub async fn read_online(app: &App, ctx: &WsCtx, req: OnlineRequest) -> Result<OnlineValues> {
    if req.views.is_empty() || req.views.len() > MAX_ONLINE_VIEWS {
        return Err(Error::Invalid(format!(
            "name between 1 and {MAX_ONLINE_VIEWS} views"
        )));
    }
    if req.entities.is_empty() || req.entities.len() > MAX_ONLINE_ENTITIES {
        return Err(Error::Invalid(format!(
            "ask for between 1 and {MAX_ONLINE_ENTITIES} entities"
        )));
    }
    let mut found: Vec<(String, String, Definition)> = Vec::new();
    for name in &req.views {
        let path = parts(name)
            .ok_or_else(|| Error::Invalid("name a view as catalog.schema.name".into()))?;
        let (entry, target) = unseen(
            catalogs::resolve(app, &ctx.workspace.id, ctx.org(), &path).await,
            "feature view",
        )?;
        if entry.kind != Kind::FeatureView {
            return Err(hidden("feature view"));
        }
        unseen(
            iam::require(
                app,
                &ctx.identity,
                ctx.org(),
                &ctx.sides,
                Privilege::Select,
                &target,
            )
            .await,
            "feature view",
        )?;
        let def = store::get(app.db.pool(), &entry.id).await?;
        if found.iter().any(|(_, id, _)| *id == entry.id) {
            return Err(Error::Invalid("a view is named once".into()));
        }
        found.push((name.clone(), entry.id, def));
    }
    // Every key the caller names must be one some view uses.
    let used: Vec<&str> = found
        .iter()
        .flat_map(|(_, _, d)| d.entities.iter().map(|e| e.key.as_str()))
        .collect();
    if let Some(bad) = req
        .entities
        .iter()
        .flat_map(Map::keys)
        .find(|k| !used.contains(&k.as_str()))
    {
        return Err(Error::Invalid(format!("no view here has the key {bad}")));
    }
    let mut rows: Vec<Map<String, Value>> = req.entities.clone();
    let now = now_ms();
    for (name, id, def) in &found {
        let link: ServerLink = match (def.online, def.connection.as_deref()) {
            (true, Some(connection)) => {
                connections::server_link(app, &ctx.workspace.id, connection)
                    .await
                    .map_err(|e| match e {
                        Error::NotFound(_) => Error::Unavailable(format!(
                            "the online store of {name} is not set up: its connection is gone"
                        )),
                        other => other,
                    })?
            }
            _ => {
                return Err(Error::Unavailable(format!(
                    "{name} has no online store: it is not set up for one"
                )));
            }
        };
        let mut keys = Vec::with_capacity(req.entities.len());
        for entity in &req.entities {
            keys.push(entity_key(def, entity).map_err(Error::Invalid)?);
        }
        let mut stored: HashMap<String, Stored> = online::read(&link, id, &keys).await?;
        for (row, key) in rows.iter_mut().zip(&keys) {
            for (feature, value) in answer(def, stored.get(key), now) {
                row.insert(format!("{name}.{feature}"), value);
            }
        }
        stored.clear();
    }
    Ok(OnlineValues { rows })
}
