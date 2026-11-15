//! Private store operations for Jupyter kernels.

use sqlx::{Any, Executor, Row};

use super::model::Kernel;
use crate::kernel::error::Result;

fn map_kernel(row: &sqlx::any::AnyRow) -> Result<Kernel> {
    Ok(Kernel {
        id: row.try_get("id")?,
        org_id: row.try_get("org_id")?,
        workspace_id: row.try_get("workspace_id")?,
        target_id: row.try_get("target_id")?,
        run_id: row.try_get("run_id")?,
        name: row.try_get("name")?,
        environment: row.try_get("environment")?,
        state: row.try_get("state")?,
        created_by: row.try_get("created_by")?,
        created_ms: row.try_get("created_ms")?,
        last_activity_ms: row.try_get("last_activity_ms")?,
        terminated_ms: row.try_get("terminated_ms")?,
    })
}

pub async fn insert<'e, E: Executor<'e, Database = Any>>(
    executor: E,
    kernel: &Kernel,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO kernels (id, org_id, workspace_id, target_id, run_id, name, environment, state, created_by, created_ms, last_activity_ms, terminated_ms) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)"
    )
    .bind(&kernel.id)
    .bind(&kernel.org_id)
    .bind(&kernel.workspace_id)
    .bind(&kernel.target_id)
    .bind(&kernel.run_id)
    .bind(&kernel.name)
    .bind(&kernel.environment)
    .bind(&kernel.state)
    .bind(&kernel.created_by)
    .bind(kernel.created_ms)
    .bind(kernel.last_activity_ms)
    .bind(kernel.terminated_ms)
    .execute(executor)
    .await?;
    Ok(())
}

pub async fn get<'e, E: Executor<'e, Database = Any>>(
    executor: E,
    workspace_id: &str,
    id: &str,
) -> Result<Option<Kernel>> {
    let row = sqlx::query(
        "SELECT id, org_id, workspace_id, target_id, run_id, name, environment, state, created_by, created_ms, last_activity_ms, terminated_ms \
         FROM kernels WHERE workspace_id = $1 AND id = $2"
    )
    .bind(workspace_id)
    .bind(id)
    .fetch_optional(executor)
    .await?;
    row.as_ref().map(map_kernel).transpose()
}

pub async fn list<'e, E: Executor<'e, Database = Any>>(
    executor: E,
    workspace_id: &str,
) -> Result<Vec<Kernel>> {
    let rows = sqlx::query(
        "SELECT id, org_id, workspace_id, target_id, run_id, name, environment, state, created_by, created_ms, last_activity_ms, terminated_ms \
         FROM kernels WHERE workspace_id = $1 ORDER BY created_ms DESC"
    )
    .bind(workspace_id)
    .fetch_all(executor)
    .await?;
    rows.iter().map(map_kernel).collect()
}

pub async fn update_state<'e, E: Executor<'e, Database = Any>>(
    executor: E,
    id: &str,
    state: &str,
    terminated_ms: i64,
) -> Result<bool> {
    let rows = sqlx::query("UPDATE kernels SET state = $1, terminated_ms = $2 WHERE id = $3")
        .bind(state)
        .bind(terminated_ms)
        .bind(id)
        .execute(executor)
        .await?
        .rows_affected();
    Ok(rows > 0)
}

pub async fn touch<'e, E: Executor<'e, Database = Any>>(
    executor: E,
    id: &str,
    now_ms: i64,
) -> Result<()> {
    sqlx::query("UPDATE kernels SET last_activity_ms = $1 WHERE id = $2")
        .bind(now_ms)
        .bind(id)
        .execute(executor)
        .await?;
    Ok(())
}

pub async fn find_idle<'e, E: Executor<'e, Database = Any>>(
    executor: E,
    cutoff_ms: i64,
) -> Result<Vec<Kernel>> {
    let rows = sqlx::query(
        "SELECT id, org_id, workspace_id, target_id, run_id, name, environment, state, created_by, created_ms, last_activity_ms, terminated_ms \
         FROM kernels WHERE state IN ('starting', 'running') AND last_activity_ms <= $1"
    )
    .bind(cutoff_ms)
    .fetch_all(executor)
    .await?;
    rows.iter().map(map_kernel).collect()
}

#[allow(dead_code)]
pub async fn delete<'e, E: Executor<'e, Database = Any>>(
    executor: E,
    workspace_id: &str,
    id: &str,
) -> Result<bool> {
    let rows = sqlx::query("DELETE FROM kernels WHERE workspace_id = $1 AND id = $2")
        .bind(workspace_id)
        .bind(id)
        .execute(executor)
        .await?
        .rows_affected();
    Ok(rows > 0)
}
