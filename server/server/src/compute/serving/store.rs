//! Storage for serving endpoint definitions.

use sqlx::Row;

use super::model::Definition;
use crate::kernel::{
    error::{Error, Result},
    now_ms,
};

pub async fn insert(conn: &mut sqlx::AnyConnection, id: &str, def: &Definition) -> Result<()> {
    sqlx::query("INSERT INTO endpoint_defs (securable_id, body, updated_ms) VALUES ($1, $2, $3)")
        .bind(id)
        .bind(encode(def)?)
        .bind(now_ms())
        .execute(conn)
        .await?;
    Ok(())
}

pub async fn replace(conn: &mut sqlx::AnyConnection, id: &str, def: &Definition) -> Result<()> {
    let changed = sqlx::query(
        "UPDATE endpoint_defs SET body = $2, updated_ms = $3 WHERE securable_id = $1 AND EXISTS
         (SELECT 1 FROM securables WHERE id = $1 AND state = 'active')",
    )
    .bind(id)
    .bind(encode(def)?)
    .bind(now_ms())
    .execute(conn)
    .await?;
    if changed.rows_affected() == 0 {
        return Err(Error::NotFound("not found".into()));
    }
    Ok(())
}

pub async fn get<'e>(
    executor: impl sqlx::Executor<'e, Database = sqlx::Any>,
    id: &str,
) -> Result<Definition> {
    let body: String = sqlx::query_scalar("SELECT body FROM endpoint_defs WHERE securable_id = $1")
        .bind(id)
        .fetch_optional(executor)
        .await?
        .ok_or_else(|| Error::NotFound("not found".into()))?;
    serde_json::from_str(&body)
        .map_err(|_| Error::Internal("invalid saved endpoint definition".into()))
}

fn encode(def: &Definition) -> Result<String> {
    serde_json::to_string(def)
        .map_err(|_| Error::Internal("could not save endpoint definition".into()))
}

/// The endpoint’s runtime settings and current run state, read in one snapshot.
pub(super) struct Runtime {
    pub run_id: String,
    pub activity_ms: i64,
    pub idle_ms: i64,
    pub state: String,
    pub cancel: bool,
}

impl Runtime {
    pub fn state(&self) -> super::model::State {
        use super::model::State;
        match (self.state.as_str(), self.cancel, self.activity_ms > 0) {
            ("" | "cancelled", _, _) | (_, true, _) => State::Stopped,
            ("queued", _, _) | ("running", _, false) => State::Starting,
            ("running", _, true) => State::Ready,
            _ => State::Failed,
        }
    }

    pub fn active(&self) -> bool {
        matches!(self.state.as_str(), "queued" | "running")
    }
}

pub async fn runtime<'e>(
    executor: impl sqlx::Executor<'e, Database = sqlx::Any>,
    id: &str,
) -> Result<Runtime> {
    let row = sqlx::query(
        "SELECT d.run_id, d.activity_ms, d.idle_ms, COALESCE(r.state, '') AS state,
         COALESCE(r.cancel, 0) AS cancel FROM endpoint_defs d
         LEFT JOIN runs r ON r.id = d.run_id WHERE d.securable_id = $1",
    )
    .bind(id)
    .fetch_optional(executor)
    .await?
    .ok_or_else(|| Error::NotFound("not found".into()))?;

    Ok(Runtime {
        run_id: row.try_get("run_id")?,
        activity_ms: row.try_get("activity_ms")?,
        idle_ms: row.try_get("idle_ms")?,
        state: row.try_get("state")?,
        cancel: row.try_get::<i64, _>("cancel")? != 0,
    })
}

pub async fn lock(conn: &mut sqlx::AnyConnection, id: &str) -> Result<()> {
    let updated = sqlx::query("UPDATE endpoint_defs SET run_id = run_id WHERE securable_id = $1")
        .bind(id)
        .execute(conn)
        .await?;
    if updated.rows_affected() == 0 {
        return Err(Error::NotFound("not found".into()));
    }
    Ok(())
}

pub async fn attach(
    conn: &mut sqlx::AnyConnection,
    spec: &super::model::ServeSpec,
    run_id: &str,
) -> Result<()> {
    lock(conn, &spec.endpoint_id).await?;
    if runtime(&mut *conn, &spec.endpoint_id).await?.active() {
        return Err(Error::Conflict(
            "this endpoint already has an active run".into(),
        ));
    }
    let idle_ms = if spec.definition.min_instances == 0 {
        spec.definition.idle_minutes * 60_000
    } else {
        0
    };
    let updated = sqlx::query(
        "UPDATE endpoint_defs SET run_id = $2, activity_ms = 0, idle_ms = $3
         WHERE securable_id = $1 AND body = $4 AND EXISTS
         (SELECT 1 FROM securables WHERE id = $1 AND state = 'active' AND owner = $5)",
    )
    .bind(&spec.endpoint_id)
    .bind(run_id)
    .bind(idle_ms)
    .bind(encode(&spec.definition)?)
    .bind(&spec.owner)
    .execute(conn)
    .await?;
    if updated.rows_affected() == 0 {
        return Err(Error::Conflict(
            "the endpoint changed while it was starting".into(),
        ));
    }
    Ok(())
}

pub async fn clear_run(conn: &mut sqlx::AnyConnection, id: &str, run: &str) -> Result<bool> {
    let updated = sqlx::query(
        "UPDATE endpoint_defs SET run_id = '', activity_ms = 0, idle_ms = 0
         WHERE securable_id = $1 AND run_id = $2",
    )
    .bind(id)
    .bind(run)
    .execute(conn)
    .await?;
    Ok(updated.rows_affected() == 1)
}

/// Cancel queued work immediately or ask the running agent to stop on its next heartbeat.
pub async fn cancel(conn: &mut sqlx::AnyConnection, id: &str, now: i64) -> Result<bool> {
    let updated = sqlx::query(
        "UPDATE runs SET cancel = 1,
         finished_ms = CASE WHEN state = 'queued' THEN $2 ELSE finished_ms END,
         state = CASE WHEN state = 'queued' THEN 'cancelled' ELSE state END
         WHERE id = $1 AND kind = 'serve' AND state IN ('queued', 'running') AND cancel = 0",
    )
    .bind(id)
    .bind(now)
    .execute(conn)
    .await?;
    Ok(updated.rows_affected() == 1)
}

pub async fn mark_ready(
    conn: &mut sqlx::AnyConnection,
    endpoint: &str,
    run: &str,
    now: i64,
) -> Result<bool> {
    let updated = sqlx::query(
        "UPDATE endpoint_defs SET activity_ms = $3
         WHERE securable_id = $1 AND run_id = $2 AND activity_ms = 0 AND EXISTS
         (SELECT 1 FROM runs WHERE id = $2 AND state = 'running' AND cancel = 0)",
    )
    .bind(endpoint)
    .bind(run)
    .bind(now)
    .execute(conn)
    .await?;
    Ok(updated.rows_affected() == 1)
}

pub async fn idle(pool: &sqlx::AnyPool, now: i64) -> Result<Vec<(String, String, String)>> {
    Ok(sqlx::query_as(
        "SELECT d.securable_id, r.org_id, r.id FROM endpoint_defs d JOIN runs r ON r.id = d.run_id
         WHERE r.state = 'running' AND r.cancel = 0 AND d.idle_ms > 0
         AND d.activity_ms > 0 AND d.activity_ms + d.idle_ms <= $1",
    )
    .bind(now)
    .fetch_all(pool)
    .await?)
}

pub async fn ids(pool: &sqlx::AnyPool, workspace: &str) -> Result<Vec<String>> {
    Ok(sqlx::query_scalar(
        "SELECT s.id FROM securables s JOIN endpoint_defs d ON s.id = d.securable_id
         WHERE s.workspace_id = $1 AND s.state = 'active' ORDER BY s.name, s.id",
    )
    .bind(workspace)
    .fetch_all(pool)
    .await?)
}

pub(super) mod calls;
pub(super) mod relay;

pub async fn stdout(
    pool: &sqlx::AnyPool,
    endpoint: &str,
    workspace: &str,
) -> Result<Option<(String, String)>> {
    Ok(sqlx::query_as(
        "SELECT r.spec, r.stdout FROM endpoint_defs d JOIN runs r ON r.id = d.run_id
         WHERE d.securable_id = $1 AND r.workspace_id = $2 AND r.kind = 'serve'",
    )
    .bind(endpoint)
    .bind(workspace)
    .fetch_optional(pool)
    .await?)
}

/// The specification of a run, as saved.
pub async fn spec_of(pool: &sqlx::AnyPool, run: &str) -> Result<Option<String>> {
    Ok(
        sqlx::query_scalar("SELECT spec FROM runs WHERE id = $1 AND kind = 'serve'")
            .bind(run)
            .fetch_optional(pool)
            .await?,
    )
}

/// Replaces a run's specification only if it is still what was read: two calls resolving at once cannot both win.
pub async fn replace_spec(
    conn: &mut sqlx::AnyConnection,
    run: &str,
    old: &str,
    new: &str,
) -> Result<bool> {
    let changed = sqlx::query(
        "UPDATE runs SET spec = $3 WHERE id = $1 AND kind = 'serve' AND state = 'running' AND cancel = 0 AND spec = $2",
    )
    .bind(run)
    .bind(old)
    .bind(new)
    .execute(conn)
    .await?;
    Ok(changed.rows_affected() == 1)
}
