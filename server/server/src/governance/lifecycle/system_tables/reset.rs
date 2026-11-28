//! Rebuild projections after an erase. Old snapshots and staged files are deleted before the task can finish.

use crate::{
    governance::{
        audit::{model::Who, service::Uow},
        catalogs::service as catalogs,
    },
    kernel::{
        error::{Error, Result},
        state::App,
    },
    storage::tables::service as tables,
};

use super::{definitions, schema_columns};

#[derive(sqlx::FromRow)]
struct Entry {
    id: String,
    workspace_id: String,
    folder: String,
    metadata: String,
    namespace: String,
    name: String,
}

pub(super) async fn rebuild(app: &App, uow: &mut Uow<'_>, org: &str) -> Result<()> {
    // The exporter takes this same organization lock before reading its sources or writing files.
    sqlx::query("UPDATE orgs SET id = id WHERE id = $1")
        .bind(org)
        .execute(&mut *uow.tx)
        .await?;
    let entries: Vec<Entry> = sqlx::query_as(
        "SELECT t.id, t.workspace_id, t.folder, t.metadata, s.name AS namespace, t.name
         FROM securables t JOIN securables s ON s.id = t.parent_id
         WHERE t.org_id = $1 AND t.kind = 'table' AND t.owner = 'system:' || t.workspace_id
           AND t.state = 'active' ORDER BY t.id",
    )
    .bind(org)
    .fetch_all(&mut *uow.tx)
    .await?;
    if entries.is_empty() {
        return Ok(());
    }
    for entry in entries {
        let definition = definitions()
            .into_iter()
            .find(|d| d.schema == entry.namespace && d.name == entry.name)
            .ok_or_else(|| Error::Internal("unknown system table in erase".into()))?;
        let expected = format!(
            "{}/system-{}/{}",
            entry.workspace_id, entry.workspace_id, entry.id
        );
        if entry.folder != expected {
            return Err(Error::Internal(
                "system table is outside its catalog".into(),
            ));
        }
        let rel = tables::reset_managed(
            app,
            &entry.folder,
            &entry.id,
            &schema_columns(definition.columns),
        )
        .await?;
        if !catalogs::advance(uow, org, &entry.id, &entry.metadata, &rel).await? {
            return Err(Error::Conflict("system table changed during erase".into()));
        }
        sqlx::query("DELETE FROM system_exported_rows WHERE table_id = $1")
            .bind(&entry.id)
            .execute(&mut *uow.tx)
            .await?;
    }
    sqlx::query("UPDATE system_exports SET next_ms = 0 WHERE workspace_id IN (SELECT id FROM workspaces WHERE org_id = $1)")
        .bind(org).execute(&mut *uow.tx).await?;
    uow.audit(org, &Who::system(""), "system.erase", "system tables", "ok")
        .await
}
