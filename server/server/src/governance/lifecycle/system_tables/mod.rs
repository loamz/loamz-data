//! Durable exports from operational records into one workspace's Iceberg catalog.

use std::{collections::HashMap, sync::Arc};

use arrow_array::{ArrayRef, Int64Array, RecordBatch, StringArray};
use arrow_schema::{DataType, Field, Schema};
use parquet::arrow::{ArrowWriter, PARQUET_FIELD_ID_META_KEY};
use sqlx::{Row, any::AnyRow};

use crate::{
    governance::{
        audit::{model::Who, service::Uow},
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
    let columns: Vec<_> = columns
        .iter()
        .map(|(name, ty)| {
            let iceberg = match ty {
                model::Type::Text => "string",
                model::Type::Long => "long",
            };
            ((*name).into(), iceberg.into(), false)
        })
        .collect();
    tables::create_managed(app, &who, &parent, name, &columns).await
}

fn parquet_error(error: parquet::errors::ParquetError) -> Error {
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
    let mut writer = ArrowWriter::try_new(Vec::new(), schema, None).map_err(parquet_error)?;
    writer.write(&batch).map_err(parquet_error)?;
    writer.into_inner().map_err(parquet_error)
}

async fn publish(
    app: &App,
    table: &Securable,
    rows: Vec<AnyRow>,
    columns: &[(&str, model::Type)],
    now: i64,
) -> Result<()> {
    if rows.is_empty() {
        return Ok(());
    }
    let keys: Vec<String> = rows
        .iter()
        .map(|r| r.try_get("source_id"))
        .collect::<std::result::Result<_, _>>()?;
    let data = parquet(&rows, columns)?;
    let row_count = i64::try_from(rows.len()).map_err(|_| Error::TooLarge)?;
    let rel = tables::stage_managed_append(app, table, &data, row_count, now).await?;
    let mut uow = Uow::begin(app).await?;
    if !catalogs::advance(&mut uow, &table.org_id, &table.id, &table.metadata, &rel).await? {
        return Err(Error::Conflict("system table changed during export".into()));
    }
    store::mark(&mut uow.tx, &table.id, &keys).await?;
    uow.audit(
        &table.org_id,
        &Who::system(""),
        "system.export",
        &format!("table {}", table.id),
        "ok",
    )
    .await?;
    uow.commit().await?;
    tables::publish_managed_hint(app, table, &rel).await;
    Ok(())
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
    for (schema, name, columns, query) in [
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
    ] {
        let entry = ensure_table(app, &root, schema, name, columns).await?;
        let rows = activity::rows(app.db.pool(), query, ws, &entry.id).await?;
        publish(app, &entry, rows, columns, now).await?;
    }
    Ok(())
}
