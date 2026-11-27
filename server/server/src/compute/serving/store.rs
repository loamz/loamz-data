//! Storage for serving endpoint definitions.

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
        "UPDATE endpoint_defs SET body = $2, updated_ms = $3 WHERE securable_id = $1 AND EXISTS          (SELECT 1 FROM securables WHERE id = $1 AND state = 'active')",
    )
        .bind(id).bind(encode(def)?).bind(now_ms()).execute(conn).await?;
    if changed.rows_affected() == 0 {
        return Err(Error::NotFound("not found".into()));
    }
    Ok(())
}

pub async fn get(pool: &sqlx::AnyPool, id: &str) -> Result<Definition> {
    let body: String = sqlx::query_scalar("SELECT body FROM endpoint_defs WHERE securable_id = $1")
        .bind(id)
        .fetch_optional(pool)
        .await?
        .ok_or_else(|| Error::NotFound("not found".into()))?;
    serde_json::from_str(&body)
        .map_err(|_| Error::Internal("invalid saved endpoint definition".into()))
}

fn encode(def: &Definition) -> Result<String> {
    serde_json::to_string(def)
        .map_err(|_| Error::Internal("could not save endpoint definition".into()))
}
