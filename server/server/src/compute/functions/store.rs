//! Private function definitions, stored with the catalog object.

use sqlx::{Any, Executor, Row};

use super::model::{Definition, Language};
use crate::kernel::{
    error::{Error, Result},
    now_ms,
};

pub async fn insert<'e, E: Executor<'e, Database = Any>>(
    executor: E,
    id: &str,
    definition: &Definition,
) -> Result<()> {
    let language = match definition.language {
        Language::Sql => "sql",
        Language::Python => "python",
    };
    let params = serde_json::to_string(&definition.parameters)
        .map_err(|_| Error::Internal("could not encode function parameters".into()))?;
    let reads = serde_json::to_string(&definition.reads)
        .map_err(|_| Error::Internal("could not encode function reads".into()))?;
    sqlx::query("INSERT INTO function_defs (securable_id, language, body, params, reads, updated_ms) VALUES ($1, $2, $3, $4, $5, $6)")
        .bind(id).bind(language).bind(&definition.body).bind(params).bind(reads).bind(now_ms())
        .execute(executor).await?;
    Ok(())
}

pub async fn get<'e, E: Executor<'e, Database = Any>>(
    executor: E,
    id: &str,
    description: &str,
) -> Result<Option<Definition>> {
    let row = sqlx::query(
        "SELECT language, body, params, reads FROM function_defs WHERE securable_id = $1",
    )
    .bind(id)
    .fetch_optional(executor)
    .await?;
    let Some(row) = row else { return Ok(None) };
    let language = match row.try_get::<String, _>("language")?.as_str() {
        "sql" => Language::Sql,
        "python" => Language::Python,
        _ => return Err(Error::Internal("invalid function language".into())),
    };
    let params: String = row.try_get("params")?;
    let reads: String = row.try_get("reads")?;
    Ok(Some(Definition {
        language,
        description: description.to_owned(),
        body: row.try_get("body")?,
        parameters: serde_json::from_str(&params)
            .map_err(|_| Error::Internal("invalid function parameters".into()))?,
        reads: serde_json::from_str(&reads)
            .map_err(|_| Error::Internal("invalid function reads".into()))?,
    }))
}

/// Candidate function IDs in one workspace, ordered for bounded pagination.
pub async fn candidates(
    app: &crate::kernel::state::App,
    workspace: &str,
    after: &str,
) -> Result<Vec<String>> {
    let rows = sqlx::query("SELECT id FROM securables WHERE workspace_id = $1 AND kind = 'function' AND state = 'active' AND id > $2 ORDER BY id LIMIT 200")
        .bind(workspace).bind(after).fetch_all(app.db.pool()).await?;
    rows.iter()
        .map(|row| row.try_get("id").map_err(Error::from))
        .collect()
}
