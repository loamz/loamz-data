use sqlx::{Any, Executor, Row};

use super::model::Task;
use crate::kernel::error::Result;

pub struct RunForErase {
    pub id: String,
    pub spec: String,
}

const COLUMNS: &str = "id, org_id, kind, subject, requested_by, on_behalf_of, state, attempts, lease_until, created_ms, last_error";

fn row(r: &sqlx::any::AnyRow) -> Result<Task> {
    Ok(Task {
        id: r.try_get("id")?,
        org_id: r.try_get("org_id")?,
        kind: r.try_get("kind")?,
        subject: r.try_get("subject")?,
        requested_by: r.try_get("requested_by")?,
        on_behalf_of: r.try_get("on_behalf_of")?,
        state: r.try_get("state")?,
        attempts: r.try_get("attempts")?,
        lease_until: r.try_get("lease_until")?,
        created_ms: r.try_get("created_ms")?,
        last_error: r.try_get("last_error")?,
    })
}

pub async fn insert<'e, E: Executor<'e, Database = Any>>(e: E, t: &Task) -> Result<()> {
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "INSERT INTO tasks ({COLUMNS}) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11)"
    )))
    .bind(&t.id)
    .bind(&t.org_id)
    .bind(&t.kind)
    .bind(&t.subject)
    .bind(&t.requested_by)
    .bind(&t.on_behalf_of)
    .bind(&t.state)
    .bind(t.attempts)
    .bind(t.lease_until)
    .bind(t.created_ms)
    .bind(&t.last_error)
    .execute(e)
    .await?;
    Ok(())
}

pub async fn get<'e, E: Executor<'e, Database = Any>>(
    e: E,
    org: &str,
    id: &str,
) -> Result<Option<Task>> {
    let r = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM tasks WHERE org_id = $1 AND id = $2"
    )))
    .bind(org)
    .bind(id)
    .fetch_optional(e)
    .await?;
    r.as_ref().map(row).transpose()
}

/// Takes the oldest task that is due, if there is one. The update only succeeds if nobody else took it first: that is
/// what makes two workers safe.
pub async fn lease(c: &mut sqlx::AnyConnection, now: i64, until: i64) -> Result<Option<Task>> {
    let due = sqlx::query("SELECT id FROM tasks WHERE state = 'pending' AND lease_until < $1 ORDER BY created_ms LIMIT 1").bind(now).fetch_optional(&mut *c).await?;
    let Some(due) = due else { return Ok(None) };
    let id: String = due.try_get("id")?;
    let taken = sqlx::query("UPDATE tasks SET lease_until = $3, attempts = attempts + 1 WHERE id = $1 AND state = 'pending' AND lease_until < $2").bind(&id).bind(now).bind(until).execute(&mut *c).await?;
    if taken.rows_affected() != 1 {
        return Ok(None);
    }
    let r = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM tasks WHERE id = $1"
    )))
    .bind(&id)
    .fetch_one(&mut *c)
    .await?;
    row(&r).map(Some)
}

pub async fn finish<'e, E: Executor<'e, Database = Any>>(e: E, id: &str) -> Result<()> {
    sqlx::query("UPDATE tasks SET state = 'done', last_error = '' WHERE id = $1")
        .bind(id)
        .execute(e)
        .await?;
    Ok(())
}

/// Leaves the task pending to be tried again at `retry_at`, or gives up.
pub async fn fail<'e, E: Executor<'e, Database = Any>>(
    e: E,
    id: &str,
    error: &str,
    retry_at: i64,
    give_up: bool,
) -> Result<()> {
    let state = if give_up { "failed" } else { "pending" };
    sqlx::query("UPDATE tasks SET state = $2, lease_until = $3, last_error = $4 WHERE id = $1")
        .bind(id)
        .bind(state)
        .bind(retry_at)
        .bind(error)
        .execute(e)
        .await?;
    Ok(())
}

pub async fn runs_for_erase(
    c: &mut sqlx::AnyConnection,
    org: &str,
    subject: &str,
) -> Result<Vec<RunForErase>> {
    let rows = sqlx::query(
        "SELECT id, spec FROM runs WHERE org_id = $1 AND (requested_by = $2 OR on_behalf_of = $2)",
    )
    .bind(org)
    .bind(subject)
    .fetch_all(&mut *c)
    .await?;
    rows.iter()
        .map(|r| {
            Ok(RunForErase {
                id: r.try_get("id")?,
                spec: r.try_get("spec")?,
            })
        })
        .collect::<std::result::Result<_, sqlx::Error>>()
        .map_err(Into::into)
}

pub async fn erase_person(
    e: &mut sqlx::AnyConnection,
    org: &str,
    principal: &str,
    subject: &str,
    tombstone: &str,
    now: i64,
) -> Result<()> {
    sqlx::query("UPDATE orgs SET created_by = $3 WHERE id = $1 AND created_by = $2")
        .bind(org)
        .bind(subject)
        .bind(tombstone)
        .execute(&mut *e)
        .await?;
    for (table, column) in [
        ("account_admins", "added_by"),
        ("workspaces", "created_by"),
        ("grants", "granted_by"),
        ("compute_targets", "created_by"),
        ("service_principals", "created_by"),
        ("storage_credentials", "created_by"),
        ("storage_locations", "created_by"),
    ] {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "UPDATE {table} SET {column} = $3 WHERE org_id = $1 AND {column} = $2"
        )))
        .bind(org)
        .bind(subject)
        .bind(tombstone)
        .execute(&mut *e)
        .await?;
    }

    sqlx::query("UPDATE tasks SET subject = $3, requested_by = CASE WHEN requested_by = $4 THEN $5 ELSE requested_by END, on_behalf_of = CASE WHEN on_behalf_of = $4 THEN $5 ELSE on_behalf_of END WHERE org_id = $1 AND (subject = $2 OR requested_by = $4 OR on_behalf_of = $4)")
            .bind(org)
            .bind(principal)
            .bind(tombstone)
            .bind(subject)
            .bind(tombstone)
            .execute(&mut *e)
            .await?;
    sqlx::query("UPDATE tasks SET last_error = REPLACE(REPLACE(last_error, $2, ''), $3, '') WHERE org_id = $1")
        .bind(org)
        .bind(subject)
        .bind(principal)
        .execute(&mut *e)
        .await?;
    sqlx::query(
        "DELETE FROM gateway_calls WHERE (person = $1 OR person = $2)
         AND workspace_id IN (SELECT id FROM workspaces WHERE org_id = $3)",
    )
    .bind(subject)
    .bind(principal)
    .bind(org)
    .execute(&mut *e)
    .await?;
    sqlx::query(
        "DELETE FROM serving_calls WHERE person = $1
         AND endpoint_id IN (SELECT id FROM securables WHERE org_id = $2)",
    )
    .bind(subject)
    .bind(org)
    .execute(&mut *e)
    .await?;
    sqlx::query("DELETE FROM function_calls WHERE caller = $1 AND run_id IN (SELECT id FROM runs WHERE org_id = $2)")
        .bind(subject).bind(org).execute(&mut *e).await?;
    sqlx::query("DELETE FROM function_callers WHERE caller = $1 AND NOT EXISTS (SELECT 1 FROM function_calls WHERE caller = $1)")
        .bind(subject).execute(&mut *e).await?;
    sqlx::query("UPDATE runs SET requested_by = CASE WHEN requested_by = $3 THEN $4 ELSE requested_by END, on_behalf_of = CASE WHEN on_behalf_of = $3 THEN $4 ELSE on_behalf_of END, title = '', spec = '', result = '', stdout = '', stderr = '', error = '', cancel = CASE WHEN state IN ('queued','running') THEN 1 ELSE cancel END, finished_ms = CASE WHEN state IN ('queued','running') THEN $5 ELSE finished_ms END, state = CASE WHEN state IN ('queued','running') THEN 'cancelled' ELSE state END WHERE org_id = $1 AND (requested_by = $2 OR on_behalf_of = $2)")
            .bind(org)
            .bind(subject)
            .bind(subject)
            .bind(tombstone)
            .bind(now)
            .execute(&mut *e)
            .await?;
    Ok(())
}

pub async fn lock_org(c: &mut sqlx::AnyConnection, org: &str) -> Result<bool> {
    let updated = sqlx::query("UPDATE orgs SET id = id WHERE id = $1")
        .bind(org)
        .execute(&mut *c)
        .await?;
    Ok(updated.rows_affected() == 1)
}
