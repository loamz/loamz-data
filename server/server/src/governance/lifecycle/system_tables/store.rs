//! Leased periodical tasks and the committed source keys of each system table.

use sqlx::{AnyConnection, AnyPool};

use crate::kernel::error::Result;

pub async fn due(pool: &AnyPool, now: i64) -> Result<Option<(String, String)>> {
    Ok(sqlx::query_as(
        "SELECT w.id, w.org_id FROM system_exports e JOIN workspaces w ON w.id = e.workspace_id
         JOIN orgs o ON o.id = w.org_id WHERE e.next_ms <= $1 AND o.suspended = 0 AND NOT EXISTS
         (SELECT 1 FROM tasks t WHERE t.subject = w.id AND t.kind = 'system.export' AND t.state = 'pending')
         ORDER BY e.next_ms, w.id LIMIT 1",
    ).bind(now).fetch_optional(pool).await?)
}

pub async fn schedule(c: &mut AnyConnection, ws: &str, now: i64, next: i64) -> Result<bool> {
    let updated = sqlx::query(
        "UPDATE system_exports SET next_ms = $3 WHERE workspace_id = $1 AND next_ms <= $2",
    )
    .bind(ws)
    .bind(now)
    .bind(next)
    .execute(c)
    .await?;
    Ok(updated.rows_affected() == 1)
}

pub const RUNS_ROWS: &str = "SELECT r.id AS source_id, r.id, r.kind, r.state,
           CASE WHEN r.on_behalf_of = '' THEN r.requested_by ELSE r.on_behalf_of END AS submitted_by,
           r.target_id AS target, NULLIF(r.started_ms, 0) AS started, r.finished_ms AS finished,
           CASE WHEN r.started_ms > 0 THEN r.started_ms - r.created_ms ELSE r.finished_ms - r.created_ms END AS queued_ms,
           CASE WHEN r.started_ms > 0 THEN r.finished_ms - r.started_ms ELSE CAST(0 AS BIGINT) END AS run_ms,
           (SELECT t.subject FROM tasks t WHERE t.id = r.schedule_task_id) AS schedule,
           (SELECT MIN(p.pipeline_id) FROM pipeline_step_runs p WHERE p.run_id = r.id) AS pipeline
         FROM runs r WHERE r.workspace_id = $1 AND r.finished_ms > 0
         AND r.state IN ('succeeded','failed','cancelled','timed_out')
         AND r.requested_by NOT LIKE 'erased:%' AND r.on_behalf_of NOT LIKE 'erased:%'
         AND NOT EXISTS (SELECT 1 FROM system_exported_rows e WHERE e.table_id = $2 AND e.source_id = r.id)
         ORDER BY r.finished_ms, r.id LIMIT 500";

/// The checkpoint uses source keys so transactions that finish out of timestamp order cannot lose rows.
pub async fn mark(c: &mut AnyConnection, table: &str, keys: &[String]) -> Result<()> {
    for key in keys {
        sqlx::query("INSERT INTO system_exported_rows (table_id, source_id) VALUES ($1, $2)")
            .bind(table)
            .bind(key)
            .execute(&mut *c)
            .await?;
    }
    Ok(())
}

pub async fn available(conn: &mut AnyConnection, org: &str, ws: &str) -> Result<bool> {
    Ok(sqlx::query(
        "SELECT w.id FROM workspaces w JOIN system_exports e ON e.workspace_id = w.id
         WHERE w.id = $1 AND w.org_id = $2 AND NOT EXISTS (
             SELECT 1 FROM tasks WHERE org_id = $2 AND kind = 'erase' AND state = 'pending')",
    )
    .bind(ws)
    .bind(org)
    .fetch_optional(conn)
    .await?
    .is_some())
}

pub async fn erased_people(conn: &mut AnyConnection, org: &str) -> Result<Vec<String>> {
    Ok(sqlx::query_scalar(
        "SELECT subject FROM tasks WHERE org_id = $1 AND kind = 'erase' AND state = 'done'
         AND subject LIKE 'erased:%'",
    )
    .bind(org)
    .fetch_all(conn)
    .await?)
}
