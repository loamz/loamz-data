//! SQL persistence for connections.

use sqlx::{Executor, Row};

use super::model::ConnectionRow;
use crate::kernel::error::Result;

pub async fn insert_connection<'e, E>(executor: E, c: &ConnectionRow) -> Result<()>
where
    E: Executor<'e, Database = sqlx::Any>,
{
    sqlx::query(
        "INSERT INTO connections (workspace_id, org_id, name, kind, host, port, database, username, secret_path, secret_version, allowed_hosts, last_tested_ms, status, created_by, created_ms, updated_ms) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16)",
    )
    .bind(&c.workspace_id)
    .bind(&c.org_id)
    .bind(&c.name)
    .bind(&c.kind)
    .bind(&c.host)
    .bind(c.port)
    .bind(&c.database)
    .bind(&c.username)
    .bind(&c.secret_path)
    .bind(c.secret_version)
    .bind(&c.allowed_hosts)
    .bind(c.last_tested_ms)
    .bind(&c.status)
    .bind(&c.created_by)
    .bind(c.created_ms)
    .bind(c.updated_ms)
    .execute(executor)
    .await?;
    Ok(())
}

pub async fn update_connection<'e, E>(executor: E, c: &ConnectionRow) -> Result<()>
where
    E: Executor<'e, Database = sqlx::Any>,
{
    sqlx::query(
        "UPDATE connections SET kind = $1, host = $2, port = $3, database = $4, username = $5, secret_path = $6, secret_version = $7, allowed_hosts = $8, updated_ms = $9 \
         WHERE workspace_id = $10 AND name = $11",
    )
    .bind(&c.kind)
    .bind(&c.host)
    .bind(c.port)
    .bind(&c.database)
    .bind(&c.username)
    .bind(&c.secret_path)
    .bind(c.secret_version)
    .bind(&c.allowed_hosts)
    .bind(c.updated_ms)
    .bind(&c.workspace_id)
    .bind(&c.name)
    .execute(executor)
    .await?;
    Ok(())
}

pub async fn delete_connection<'e, E: Executor<'e, Database = sqlx::Any>>(
    executor: E,
    workspace: &str,
    name: &str,
) -> Result<bool> {
    let affected = sqlx::query("DELETE FROM connections WHERE workspace_id = $1 AND name = $2")
        .bind(workspace)
        .bind(name)
        .execute(executor)
        .await?
        .rows_affected();
    Ok(affected > 0)
}

fn map_row(r: &sqlx::any::AnyRow) -> Result<ConnectionRow> {
    Ok(ConnectionRow {
        workspace_id: r.try_get("workspace_id")?,
        org_id: r.try_get("org_id")?,
        name: r.try_get("name")?,
        kind: r.try_get("kind")?,
        host: r.try_get("host")?,
        port: r.try_get("port")?,
        database: r.try_get("database")?,
        username: r.try_get("username")?,
        secret_path: r.try_get("secret_path")?,
        secret_version: r.try_get("secret_version")?,
        allowed_hosts: r.try_get("allowed_hosts")?,
        last_tested_ms: r.try_get("last_tested_ms")?,
        status: r.try_get("status")?,
        created_by: r.try_get("created_by")?,
        created_ms: r.try_get("created_ms")?,
        updated_ms: r.try_get("updated_ms")?,
    })
}

pub async fn get_connection(
    pool: &sqlx::AnyPool,
    workspace: &str,
    name: &str,
) -> Result<Option<ConnectionRow>> {
    let opt = sqlx::query(
        "SELECT workspace_id, org_id, name, kind, host, port, database, username, secret_path, secret_version, allowed_hosts, last_tested_ms, status, created_by, created_ms, updated_ms \
         FROM connections WHERE workspace_id = $1 AND name = $2",
    )
    .bind(workspace)
    .bind(name)
    .fetch_optional(pool)
    .await?;

    opt.map(|r| map_row(&r)).transpose()
}

pub async fn list_connections(pool: &sqlx::AnyPool, workspace: &str) -> Result<Vec<ConnectionRow>> {
    let rows = sqlx::query(
        "SELECT workspace_id, org_id, name, kind, host, port, database, username, secret_path, secret_version, allowed_hosts, last_tested_ms, status, created_by, created_ms, updated_ms \
         FROM connections WHERE workspace_id = $1 ORDER BY name",
    )
    .bind(workspace)
    .fetch_all(pool)
    .await?;

    rows.iter().map(map_row).collect()
}

pub async fn update_test_status(
    pool: &sqlx::AnyPool,
    workspace: &str,
    name: &str,
    status: &str,
    tested_ms: i64,
) -> Result<()> {
    sqlx::query(
        "UPDATE connections SET status = $1, last_tested_ms = $2, updated_ms = $2 WHERE workspace_id = $3 AND name = $4",
    )
    .bind(status)
    .bind(tested_ms)
    .bind(workspace)
    .bind(name)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn connection_exists(pool: &sqlx::AnyPool, workspace: &str, name: &str) -> Result<bool> {
    let count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM connections WHERE workspace_id = $1 AND name = $2",
    )
    .bind(workspace)
    .bind(name)
    .fetch_one(pool)
    .await?;
    Ok(count > 0)
}
