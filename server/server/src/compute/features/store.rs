//! Storage for feature view definitions and the history of the jobs that touched them.

use sqlx::Row;

use super::model::Definition;
use crate::kernel::{
    error::{Error, Result},
    now_ms,
};

fn encode(def: &Definition) -> Result<String> {
    serde_json::to_string(def)
        .map_err(|_| Error::Internal("could not save the feature definition".into()))
}

pub async fn insert(conn: &mut sqlx::AnyConnection, id: &str, def: &Definition) -> Result<()> {
    sqlx::query("INSERT INTO feature_defs (securable_id, body, updated_ms) VALUES ($1, $2, $3)")
        .bind(id)
        .bind(encode(def)?)
        .bind(now_ms())
        .execute(conn)
        .await?;
    Ok(())
}

pub async fn replace(conn: &mut sqlx::AnyConnection, id: &str, def: &Definition) -> Result<()> {
    let changed = sqlx::query(
        "UPDATE feature_defs SET body = $2, updated_ms = $3 WHERE securable_id = $1 AND EXISTS \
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
    let body: String = sqlx::query_scalar("SELECT body FROM feature_defs WHERE securable_id = $1")
        .bind(id)
        .fetch_optional(executor)
        .await?
        .ok_or_else(|| Error::NotFound("not found".into()))?;
    serde_json::from_str(&body)
        .map_err(|_| Error::Internal("invalid saved feature definition".into()))
}

/// The workspace of a view and its definition, whatever state its catalog entry is in (a drop has already marked it).
pub async fn placed(pool: &sqlx::AnyPool, id: &str) -> Result<Option<(String, Definition)>> {
    let row: Option<(String, String)> = sqlx::query_as(
        "SELECT s.workspace_id, d.body FROM securables s JOIN feature_defs d ON d.securable_id = s.id WHERE s.id = $1",
    )
    .bind(id)
    .fetch_optional(pool)
    .await?;
    row.map(|(workspace, body)| {
        serde_json::from_str(&body)
            .map(|def| (workspace, def))
            .map_err(|_| Error::Internal("invalid saved feature definition".into()))
    })
    .transpose()
}

/// The ids of a workspace's active feature views, by name.
pub async fn ids(pool: &sqlx::AnyPool, workspace: &str) -> Result<Vec<String>> {
    Ok(sqlx::query_scalar(
        "SELECT s.id FROM securables s JOIN feature_defs d ON s.id = d.securable_id \
         WHERE s.workspace_id = $1 AND s.state = 'active' ORDER BY s.name, s.id",
    )
    .bind(workspace)
    .fetch_all(pool)
    .await?)
}

/// One job that touched a view, with how it went.
pub struct History {
    pub run_id: String,
    pub op: String,
    pub requested_by: String,
    pub created_ms: i64,
    pub state: String,
    pub started_ms: i64,
    pub finished_ms: i64,
    pub stdout: String,
}

/// The last jobs of a view, newest first.
pub async fn history(pool: &sqlx::AnyPool, view: &str, limit: i64) -> Result<Vec<History>> {
    let rows = sqlx::query(
        "SELECT f.run_id, f.op, f.requested_by, f.created_ms, r.state, r.started_ms, r.finished_ms, r.stdout \
         FROM feature_runs f JOIN runs r ON r.id = f.run_id WHERE f.view_id = $1 \
         ORDER BY f.created_ms DESC, f.run_id LIMIT $2",
    )
    .bind(view)
    .bind(limit)
    .fetch_all(pool)
    .await?;
    rows.iter()
        .map(|r| {
            Ok(History {
                run_id: r.try_get("run_id")?,
                op: r.try_get("op")?,
                requested_by: r.try_get("requested_by")?,
                created_ms: r.try_get("created_ms")?,
                state: r.try_get("state")?,
                started_ms: r.try_get("started_ms")?,
                finished_ms: r.try_get("finished_ms")?,
                stdout: r.try_get("stdout")?,
            })
        })
        .collect()
}

/// When the last materialization of a view finished well.
pub async fn last_materialized(pool: &sqlx::AnyPool, view: &str) -> Result<Option<i64>> {
    Ok(sqlx::query_scalar(
        "SELECT MAX(r.finished_ms) FROM feature_runs f JOIN runs r ON r.id = f.run_id \
         WHERE f.view_id = $1 AND f.op = 'materialize' AND r.state = 'succeeded'",
    )
    .bind(view)
    .fetch_one(pool)
    .await?)
}
