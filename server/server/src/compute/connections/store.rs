//! SQL persistence for connections.

use sqlx::{Executor, Row};

use super::model::ConnectionRow;
use crate::kernel::error::Result;

const COLS: &str = "id, workspace_id, org_id, name, kind, host, port, database, username, tls_mode, ca_pem, secret_path, secret_version, allowed_hosts, last_tested_ms, status, created_by, created_ms, updated_ms";

pub async fn insert_connection<'e, E>(executor: E, c: &ConnectionRow) -> Result<()>
where
    E: Executor<'e, Database = sqlx::Any>,
{
    sqlx::query(
        "INSERT INTO connections (id, workspace_id, org_id, name, kind, host, port, database, username, tls_mode, ca_pem, secret_path, secret_version, allowed_hosts, last_tested_ms, status, created_by, created_ms, updated_ms) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18, $19)",
    )
    .bind(&c.id)
    .bind(&c.workspace_id)
    .bind(&c.org_id)
    .bind(&c.name)
    .bind(&c.kind)
    .bind(&c.host)
    .bind(c.port)
    .bind(&c.database)
    .bind(&c.username)
    .bind(&c.tls_mode)
    .bind(&c.ca_pem)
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

pub async fn set_secret_version<'e, E>(
    executor: E,
    workspace: &str,
    name: &str,
    version: i64,
) -> Result<()>
where
    E: Executor<'e, Database = sqlx::Any>,
{
    sqlx::query("UPDATE connections SET secret_version = $1 WHERE workspace_id = $2 AND name = $3")
        .bind(version)
        .bind(workspace)
        .bind(name)
        .execute(executor)
        .await?;
    Ok(())
}

pub async fn update_connection<'e, E>(executor: E, c: &ConnectionRow) -> Result<()>
where
    E: Executor<'e, Database = sqlx::Any>,
{
    sqlx::query(
        "UPDATE connections SET kind = $1, host = $2, port = $3, database = $4, username = $5, tls_mode = $6, ca_pem = $7, secret_path = $8, secret_version = $9, allowed_hosts = $10, updated_ms = $11 \
         WHERE workspace_id = $12 AND name = $13",
    )
    .bind(&c.kind)
    .bind(&c.host)
    .bind(c.port)
    .bind(&c.database)
    .bind(&c.username)
    .bind(&c.tls_mode)
    .bind(&c.ca_pem)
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

pub async fn update_test_status<'e, E: Executor<'e, Database = sqlx::Any>>(
    executor: E,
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
    .execute(executor)
    .await?;
    Ok(())
}

fn map_row(r: &sqlx::any::AnyRow) -> Result<ConnectionRow> {
    Ok(ConnectionRow {
        id: r.try_get("id")?,
        workspace_id: r.try_get("workspace_id")?,
        org_id: r.try_get("org_id")?,
        name: r.try_get("name")?,
        kind: r.try_get("kind")?,
        host: r.try_get("host")?,
        port: r.try_get("port")?,
        database: r.try_get("database")?,
        username: r.try_get("username")?,
        tls_mode: r.try_get("tls_mode")?,
        ca_pem: r.try_get("ca_pem")?,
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
    let q = format!("SELECT {COLS} FROM connections WHERE workspace_id = $1 AND name = $2");
    let row = sqlx::query(sqlx::AssertSqlSafe(q.as_str()))
        .bind(workspace)
        .bind(name)
        .fetch_optional(pool)
        .await?;
    row.as_ref().map(map_row).transpose()
}

pub async fn list_connections(pool: &sqlx::AnyPool, workspace: &str) -> Result<Vec<ConnectionRow>> {
    let q = format!("SELECT {COLS} FROM connections WHERE workspace_id = $1 ORDER BY name");
    let rows = sqlx::query(sqlx::AssertSqlSafe(q.as_str()))
        .bind(workspace)
        .fetch_all(pool)
        .await?;
    rows.iter().map(map_row).collect()
}
