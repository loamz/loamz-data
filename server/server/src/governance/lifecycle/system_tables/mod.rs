//! Durable exports from operational records into one workspace's Iceberg catalog.

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

use arrow_array::{ArrayRef, Int64Array, RecordBatch, StringArray};
use arrow_schema::{DataType, Field, Schema};
use parquet::arrow::{ArrowWriter, PARQUET_FIELD_ID_META_KEY};
use sqlx::{Row, any::AnyRow};

use crate::{
    governance::{
        audit::{
            model::{Who, tombstone},
            service::Uow,
        },
        catalogs::{
            model::{Draft, Kind, Securable},
            service as catalogs,
        },
    },
    kernel::{
        auth::{Identity, Kind as IdentityKind},
        error::{Error, Result},
        state::App,
    },
    storage::tables::service as tables,
};

use super::{
    model::{Task, TaskKind},
    store as tasks,
};

mod activity;
mod model;
mod reset;
mod store;

const INTERVAL_MS: i64 = 180_000;

fn identity() -> Identity {
    Identity {
        subject: "system".into(),
        kind: IdentityKind::Person,
        client: "system-export".into(),
        name: String::new(),
        email: String::new(),
        groups: vec![],
        orgs: vec![],
        roles: vec![],
        actor: None,
        scope: None,
        confined_to: None,
        only_catalogs: None,
    }
}

pub async fn enqueue(app: &App, now: i64) -> Result<bool> {
    let Some((ws, org)) = store::due(app.db.pool(), now).await? else {
        return Ok(false);
    };
    let mut uow = Uow::begin(app).await?;
    if !store::schedule(&mut uow.tx, &ws, now, now + INTERVAL_MS).await? {
        return Ok(false);
    }
    let mut task = super::service::new_task(&org, &identity(), TaskKind::SystemExport, &ws);
    task.created_ms = now;
    tasks::insert(&mut *uow.tx, &task).await?;
    uow.audit(
        &org,
        &Who::system(""),
        "system.export.queued",
        &format!("workspace {ws}"),
        "ok",
    )
    .await?;
    uow.commit().await?;
    Ok(true)
}

async fn find(app: &App, org: &str, ws: &str, names: &[&str]) -> Result<Option<Securable>> {
    let path: Vec<_> = names.iter().map(|name| (*name).to_owned()).collect();
    match catalogs::resolve(app, ws, org, &path).await {
        Ok((entry, target)) if target.is_read_only_system() => Ok(Some(entry)),
        Ok(_) => Err(Error::Internal(
            "system catalog is not owned by the server".into(),
        )),
        Err(Error::NotFound(_)) => Ok(None),
        Err(error) => Err(error),
    }
}

async fn ensure_table(
    app: &App,
    root: &Securable,
    schema: &str,
    name: &str,
    columns: &[(&str, model::Type)],
) -> Result<Securable> {
    let ws = &root.workspace_id;
    let org = &root.org_id;
    let who = identity();
    let parent = if let Some(entry) = find(app, org, ws, &[catalogs::SYSTEM, schema]).await? {
        entry
    } else {
        catalogs::create_system(
            app,
            &who,
            ws,
            org,
            &root.owner,
            Draft {
                kind: Kind::Schema,
                parent_id: root.id.clone(),
                name: schema.into(),
                classification: String::new(),
                placement: String::new(),
                consistency: String::new(),
                location: None,
                table: None,
            },
        )
        .await?
    };
    if let Some(entry) = find(app, org, ws, &[catalogs::SYSTEM, schema, name]).await? {
        return Ok(entry);
    }
    tables::create_managed(app, &who, &parent, name, &schema_columns(columns)).await
}

fn schema_columns(columns: &[(&str, model::Type)]) -> Vec<(String, String, bool)> {
    columns
        .iter()
        .map(|(name, ty)| {
            let iceberg = match ty {
                model::Type::Text => "string",
                model::Type::Long => "long",
            };
            ((*name).into(), iceberg.into(), false)
        })
        .collect()
}

struct Definition {
    schema: &'static str,
    name: &'static str,
    columns: &'static [(&'static str, model::Type)],
    query: &'static str,
}

fn definitions() -> [Definition; 5] {
    [
        ("compute", "runs", model::RUNS, store::RUNS_ROWS),
        (
            "ai",
            "gateway_calls",
            activity::GATEWAY,
            activity::GATEWAY_ROWS,
        ),
        (
            "ai",
            "serving_calls",
            activity::SERVING,
            activity::SERVING_ROWS,
        ),
        (
            "access",
            "lineage",
            activity::LINEAGE,
            activity::LINEAGE_ROWS,
        ),
        ("access", "audit", activity::AUDIT, activity::AUDIT_ROWS),
    ]
    .map(|(schema, name, columns, query)| Definition {
        schema,
        name,
        columns,
        query,
    })
}

fn parquet_error(error: &parquet::errors::ParquetError) -> Error {
    Error::Internal(format!("writing system table: {error}"))
}

fn parquet(rows: &[AnyRow], columns: &[(&str, model::Type)]) -> Result<Vec<u8>> {
    let mut fields = Vec::new();
    let mut arrays: Vec<ArrayRef> = Vec::new();
    for (position, (name, kind)) in columns.iter().enumerate() {
        let ty = match kind {
            model::Type::Text => {
                let data: Vec<Option<String>> = rows
                    .iter()
                    .map(|row| row.try_get(*name))
                    .collect::<std::result::Result<_, _>>()?;
                arrays.push(Arc::new(StringArray::from(data)));
                DataType::Utf8
            }
            model::Type::Long => {
                let data: Vec<Option<i64>> = rows
                    .iter()
                    .map(|row| row.try_get(*name))
                    .collect::<std::result::Result<_, _>>()?;
                arrays.push(Arc::new(Int64Array::from(data)));
                DataType::Int64
            }
        };
        fields.push(Field::new(*name, ty, true).with_metadata(HashMap::from([(
            PARQUET_FIELD_ID_META_KEY.to_owned(),
            (position + 1).to_string(),
        )])));
    }
    let schema = Arc::new(Schema::new(fields));
    let batch = RecordBatch::try_new(schema.clone(), arrays)
        .map_err(|error| Error::Internal(format!("building system table batch: {error}")))?;
    let mut writer =
        ArrowWriter::try_new(Vec::new(), schema, None).map_err(|error| parquet_error(&error))?;
    writer
        .write(&batch)
        .map_err(|error| parquet_error(&error))?;
    writer.into_inner().map_err(|error| parquet_error(&error))
}

async fn publish(app: &App, table: &Securable, definition: &Definition, now: i64) -> Result<()> {
    let org = &table.org_id;
    let ws = &table.workspace_id;
    let mut uow = Uow::begin(app).await?;
    // Holding the org lock across source reads and storage writes prevents an older export
    // from bringing back files removed by an erase, even on another server.
    uow.audit(
        org,
        &Who::system(""),
        "system.export",
        &format!("table {}", table.id),
        "ok",
    )
    .await?;
    if !store::available(&mut uow.tx, org, ws).await? {
        return Ok(());
    }
    if !catalogs::advance(&mut uow, org, &table.id, &table.metadata, &table.metadata).await? {
        return Err(Error::Conflict("system table changed during export".into()));
    }
    let source = activity::rows(&mut *uow.tx, definition.query, ws, &table.id).await?;
    if source.is_empty() {
        return Ok(());
    }

    let erased: HashSet<String> = if definition.name == "gateway_calls" {
        store::erased_people(&mut uow.tx, org)
            .await?
            .into_iter()
            .collect()
    } else {
        HashSet::new()
    };
    let mut keys = Vec::with_capacity(source.len());
    let mut rows = Vec::with_capacity(source.len());
    for row in source {
        keys.push(row.try_get("source_id")?);
        if !erased.is_empty() {
            let person: String = row.try_get("person")?;
            let person = person.strip_prefix("user:").unwrap_or(&person);
            if erased.contains(&tombstone(org, person)) {
                continue;
            }
        }
        rows.push(row);
    }
    let rel = if rows.is_empty() {
        None
    } else {
        let data = parquet(&rows, definition.columns)?;
        let count = i64::try_from(rows.len()).map_err(|_| Error::TooLarge)?;
        let rel = tables::stage_managed_append(app, table, &data, count, now).await?;
        if !catalogs::advance(&mut uow, org, &table.id, &table.metadata, &rel).await? {
            return Err(Error::Conflict("system table changed during export".into()));
        }
        Some(rel)
    };
    store::mark(&mut uow.tx, &table.id, &keys).await?;
    uow.commit().await?;
    if let Some(rel) = rel {
        tables::publish_managed_hint(app, table, &rel).await;
    }
    Ok(())
}

pub(super) async fn erase(app: &App, uow: &mut Uow<'_>, org: &str) -> Result<()> {
    reset::rebuild(app, uow, org).await
}

pub async fn export(app: &App, task: &Task, now: i64) -> Result<()> {
    let ws = &task.subject;
    let org = &task.org_id;
    let Some(root) = catalogs::system_catalog(app, org, ws)
        .await?
        .filter(|entry| entry.state == "active")
    else {
        return Ok(());
    };
    for definition in definitions() {
        let entry = ensure_table(
            app,
            &root,
            definition.schema,
            definition.name,
            definition.columns,
        )
        .await?;
        publish(app, &entry, &definition, now).await?;
    }
    Ok(())
}
