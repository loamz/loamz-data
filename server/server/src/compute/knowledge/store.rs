use sqlx::{Any, Executor, Row};

use super::model::MAX_CHUNKS;
use crate::kernel::error::{Error, Result};

#[derive(Clone, Debug)]
pub struct IndexTask {
    pub run_id: String,
    pub kb_id: String,
    pub output_volume_id: String,
    pub requested_by: String,
    pub rebuild: bool,
    pub worker_id: String,
}

#[derive(Clone, Debug)]
#[allow(clippy::struct_field_names)]
pub struct Chunk {
    pub chunk_id: String,
    pub source_id: String,
    pub source_kind: String,
    pub path: String,
    pub section: String,
    pub title: String,
    pub text: String,
    pub tokens: Vec<String>,
    pub embedding: Vec<u8>,
}

#[derive(Clone, Debug)]
pub struct Outline {
    pub source_id: String,
    pub path: String,
    pub node_id: String,
    pub parent_id: String,
    pub title: String,
    pub level: i64,
    pub text: String,
}

pub async fn definition<'e, E: Executor<'e, Database = Any>>(
    e: E,
    id: &str,
) -> Result<Option<String>> {
    let row = sqlx::query("SELECT body FROM kb_defs WHERE securable_id = $1")
        .bind(id)
        .fetch_optional(e)
        .await?;
    row.map(|r| r.try_get("body").map_err(Error::from))
        .transpose()
}

pub async fn insert_definition<'e, E: Executor<'e, Database = Any>>(
    e: E,
    id: &str,
    body: &str,
    now: i64,
) -> Result<()> {
    sqlx::query("INSERT INTO kb_defs (securable_id, body, updated_ms) VALUES ($1, $2, $3)")
        .bind(id)
        .bind(body)
        .bind(now)
        .execute(e)
        .await?;
    Ok(())
}

/// What the vectors of a knowledge base are: how many numbers each has and which model made them (0 and "" before anything was embedded).
pub async fn vector_info<'e, E: Executor<'e, Database = Any>>(
    e: E,
    id: &str,
) -> Result<(usize, String)> {
    let row =
        sqlx::query("SELECT vector_size, embedding_model FROM kb_defs WHERE securable_id = $1")
            .bind(id)
            .fetch_optional(e)
            .await?
            .ok_or_else(|| Error::NotFound("not found".into()))?;
    let size: i64 = row.try_get("vector_size")?;
    Ok((
        usize::try_from(size).unwrap_or(0),
        row.try_get("embedding_model")?,
    ))
}

pub async fn set_vector_info<'e, E: Executor<'e, Database = Any>>(
    e: E,
    id: &str,
    size: usize,
    model: &str,
) -> Result<()> {
    sqlx::query(
        "UPDATE kb_defs SET vector_size = $2, embedding_model = $3 WHERE securable_id = $1",
    )
    .bind(id)
    .bind(i64::try_from(size).unwrap_or(i64::MAX))
    .bind(model)
    .execute(e)
    .await?;
    Ok(())
}

pub async fn state_hashes(
    e: &mut sqlx::AnyConnection,
    kb_id: &str,
) -> Result<Vec<(String, String, String)>> {
    let rows = sqlx::query("SELECT source_id, path, content_hash FROM kb_state WHERE kb_id = $1")
        .bind(kb_id)
        .fetch_all(e)
        .await?;
    rows.iter()
        .map(|r| {
            Ok((
                r.try_get("source_id")?,
                r.try_get("path")?,
                r.try_get("content_hash")?,
            ))
        })
        .collect()
}

pub async fn output_folder<'e, E: Executor<'e, Database = Any>>(
    e: E,
    id: &str,
) -> Result<Option<(String, String)>> {
    let row = sqlx::query(
        "SELECT s.folder, s.workspace_id FROM securables s \
         WHERE s.id = $1 AND s.kind = 'volume' AND s.state = 'active'",
    )
    .bind(id)
    .fetch_optional(e)
    .await?;
    row.map(|r| Ok((r.try_get("folder")?, r.try_get("workspace_id")?)))
        .transpose()
}

pub async fn claim(app: &crate::kernel::state::App, now: i64) -> Result<Option<IndexTask>> {
    let row = sqlx::query(
        "SELECT i.run_id, i.kb_id, i.output_volume_id, i.requested_by, i.rebuild, r.state AS run_state \
         FROM kb_index_runs i JOIN runs r ON r.id = i.run_id \
         WHERE ((i.state = 'queued' AND r.state IN ('succeeded', 'failed', 'cancelled', 'timed_out')) \
             OR (i.state = 'processing' AND i.lease_until < $1 AND r.state = 'succeeded')) \
           AND NOT EXISTS (SELECT 1 FROM kb_index_runs active \
             WHERE active.kb_id = i.kb_id AND active.state = 'processing' AND active.lease_until >= $1) \
         ORDER BY i.created_ms LIMIT 1",
    )
    .bind(now)
    .fetch_optional(app.db.pool())
    .await?;
    let Some(row) = row else { return Ok(None) };
    let run_state: String = row.try_get("run_state")?;
    let run_id: String = row.try_get("run_id")?;
    if run_state != "succeeded" {
        sqlx::query(
            "UPDATE kb_index_runs SET state = 'failed', error = $3, updated_ms = $2 \
             WHERE run_id = $1 AND state = 'queued'",
        )
        .bind(&run_id)
        .bind(now)
        .bind(format!(
            "the indexing job did not succeed (it {})",
            run_state.replace('_', " ")
        ))
        .execute(app.db.pool())
        .await?;
        return Ok(None);
    }

    let worker_id = crate::kernel::new_id();
    let until = now.saturating_add(10 * 60 * 1000);
    let claimed = sqlx::query(
        "UPDATE kb_index_runs SET state = 'processing', worker_id = $2, lease_until = $3, \
         attempts = attempts + 1, updated_ms = $4 \
         WHERE run_id = $1 AND (state = 'queued' OR (state = 'processing' AND lease_until < $4))",
    )
    .bind(&run_id)
    .bind(&worker_id)
    .bind(until)
    .bind(now)
    .execute(app.db.pool())
    .await;
    match claimed {
        Ok(done) if done.rows_affected() == 1 => Ok(Some(IndexTask {
            run_id,
            kb_id: row.try_get("kb_id")?,
            output_volume_id: row.try_get("output_volume_id")?,
            requested_by: row.try_get("requested_by")?,
            rebuild: row.try_get::<i64, _>("rebuild")? != 0,
            worker_id,
        })),
        Ok(_) => Ok(None),
        Err(sqlx::Error::Database(error)) if error.is_unique_violation() => Ok(None),
        Err(error) => Err(error.into()),
    }
}

pub async fn chunks<'e, E: Executor<'e, Database = Any>>(
    e: E,
    kb_id: &str,
    source_ids: &[String],
) -> Result<Vec<Chunk>> {
    if source_ids.is_empty() {
        return Ok(Vec::new());
    }
    let source_placeholders = placeholders(2, source_ids.len());
    let limit_parameter = source_ids.len() + 2;
    let sql = format!(
        "SELECT chunk_id, source_id, source_kind, path, section, title, text, tokens, embedding \
         FROM kb_chunks WHERE kb_id = $1 AND source_id IN ({source_placeholders}) LIMIT ${limit_parameter}"
    );
    let mut query = sqlx::query(&sql).bind(kb_id);
    for source_id in source_ids {
        query = query.bind(source_id);
    }
    let rows = query
        .bind(i64::try_from(MAX_CHUNKS + 1).unwrap_or(i64::MAX))
        .fetch_all(e)
        .await?;
    if rows.len() > MAX_CHUNKS {
        return Err(Error::Unavailable(
            "this knowledge base is larger than the search limit".into(),
        ));
    }
    rows.iter()
        .map(|r| {
            let tokens: String = r.try_get("tokens")?;
            Ok(Chunk {
                chunk_id: r.try_get("chunk_id")?,
                source_id: r.try_get("source_id")?,
                source_kind: r.try_get("source_kind")?,
                path: r.try_get("path")?,
                section: r.try_get("section")?,
                title: r.try_get("title")?,
                text: r.try_get("text")?,
                tokens: serde_json::from_str(&tokens)
                    .map_err(|e| Error::Internal(format!("bad stored knowledge tokens: {e}")))?,
                embedding: r.try_get("embedding")?,
            })
        })
        .collect()
}

pub async fn outline<'e, E: Executor<'e, Database = Any>>(
    e: E,
    kb_id: &str,
    path: &str,
    source_ids: &[String],
) -> Result<Vec<Outline>> {
    if source_ids.is_empty() {
        return Ok(Vec::new());
    }
    let source_placeholders = placeholders(4, source_ids.len());
    let limit_parameter = source_ids.len() + 4;
    let sql = format!(
        "SELECT source_id, path, node_id, parent_id, title, level, text FROM kb_outline \
         WHERE kb_id = $1 AND ($2 = '' OR path = $2 OR path LIKE $3 ESCAPE '\\') \
           AND source_id IN ({source_placeholders}) \
         ORDER BY path, level, title LIMIT ${limit_parameter}"
    );
    let mut query = sqlx::query(&sql)
        .bind(kb_id)
        .bind(path)
        .bind(format!("{}/%", escape_like(path)));
    for source_id in source_ids {
        query = query.bind(source_id);
    }
    let rows = query.bind(5001_i64).fetch_all(e).await?;
    if rows.len() > 5000 {
        return Err(Error::Invalid(
            "outline is larger than 5000 sections".into(),
        ));
    }
    rows.iter()
        .map(|r| {
            Ok(Outline {
                source_id: r.try_get("source_id")?,
                path: r.try_get("path")?,
                node_id: r.try_get("node_id")?,
                parent_id: r.try_get("parent_id")?,
                title: r.try_get("title")?,
                level: r.try_get("level")?,
                text: r.try_get("text")?,
            })
        })
        .collect()
}

pub async fn section<'e, E: Executor<'e, Database = Any>>(
    e: E,
    kb_id: &str,
    path: &str,
    node_id: &str,
) -> Result<Option<Outline>> {
    let row = sqlx::query(
        "SELECT source_id, path, node_id, parent_id, title, level, text FROM kb_outline \
         WHERE kb_id = $1 AND path = $2 AND node_id = $3",
    )
    .bind(kb_id)
    .bind(path)
    .bind(node_id)
    .fetch_optional(e)
    .await?;
    row.map(|r| {
        Ok(Outline {
            source_id: r.try_get("source_id")?,
            path: r.try_get("path")?,
            node_id: r.try_get("node_id")?,
            parent_id: r.try_get("parent_id")?,
            title: r.try_get("title")?,
            level: r.try_get("level")?,
            text: r.try_get("text")?,
        })
    })
    .transpose()
}

pub async fn graph_matches(
    e: &mut sqlx::AnyConnection,
    kb_id: &str,
    terms: &[String],
    source_ids: &[String],
) -> Result<Vec<String>> {
    if source_ids.is_empty() {
        return Ok(Vec::new());
    }
    let source_placeholders = placeholders(2, source_ids.len());
    let term_parameter = source_ids.len() + 2;
    let limit_parameter = term_parameter + 1;
    let sql = format!(
        "SELECT DISTINCT chunk_id FROM kb_graph_nodes \
         WHERE kb_id = $1 AND source_id IN ({source_placeholders}) \
           AND LOWER(name) LIKE ${term_parameter} LIMIT ${limit_parameter}"
    );
    let mut ids = Vec::new();
    for term in terms {
        let mut query = sqlx::query(&sql).bind(kb_id);
        for source_id in source_ids {
            query = query.bind(source_id);
        }
        let rows = query
            .bind(format!("%{term}%"))
            .bind(i64::try_from(MAX_CHUNKS + 1).unwrap_or(i64::MAX))
            .fetch_all(&mut *e)
            .await?;
        if rows.len() > MAX_CHUNKS {
            return Err(Error::Unavailable(
                "this knowledge base is larger than the search limit".into(),
            ));
        }
        for row in rows {
            let id: String = row.try_get("chunk_id")?;
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
    }
    if ids.len() > MAX_CHUNKS {
        return Err(Error::Unavailable(
            "this knowledge base is larger than the search limit".into(),
        ));
    }
    Ok(ids)
}

fn escape_like(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_")
}

pub async fn sources<'e, E: Executor<'e, Database = Any>>(
    e: E,
    kb_id: &str,
) -> Result<Vec<String>> {
    let rows = sqlx::query(
        "SELECT source_id FROM kb_chunks WHERE kb_id = $1 \
         UNION SELECT source_id FROM kb_outline WHERE kb_id = $1 \
         UNION SELECT source_id FROM kb_graph_nodes WHERE kb_id = $1 \
         UNION SELECT source_id FROM kb_graph_edges WHERE kb_id = $1",
    )
    .bind(kb_id)
    .fetch_all(e)
    .await?;
    rows.iter()
        .map(|row| row.try_get("source_id").map_err(Error::from))
        .collect()
}

fn placeholders(first: usize, count: usize) -> String {
    (first..first + count)
        .map(|parameter| format!("${parameter}"))
        .collect::<Vec<_>>()
        .join(", ")
}

pub fn vector_bytes(vector: &[f32]) -> Vec<u8> {
    vector.iter().flat_map(|v| v.to_le_bytes()).collect()
}

pub fn decode_vector(bytes: &[u8], size: usize) -> Option<Vec<f32>> {
    if size == 0 || bytes.len() != size * std::mem::size_of::<f32>() {
        return None;
    }
    let vector: Vec<f32> = bytes
        .chunks_exact(4)
        .map(|chunk| f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]))
        .collect();
    vector.iter().all(|v| v.is_finite()).then_some(vector)
}

/// What an index has done so far: its newest run, and how much it holds.
pub struct Status {
    pub last_run: Option<(String, String, String, i64)>,
    pub documents: i64,
    pub chunks: i64,
    pub indexed_ms: Option<i64>,
}

pub async fn status<'e, E: Executor<'e, Database = Any> + Copy>(e: E, id: &str) -> Result<Status> {
    let run = sqlx::query(
        "SELECT run_id, state, error, updated_ms FROM kb_index_runs WHERE kb_id = $1 ORDER BY created_ms DESC, run_id DESC LIMIT 1",
    )
    .bind(id)
    .fetch_optional(e)
    .await?;
    let last_run = run
        .map(|r| {
            Ok::<_, Error>((
                r.try_get("run_id")?,
                r.try_get("state")?,
                r.try_get("error")?,
                r.try_get("updated_ms")?,
            ))
        })
        .transpose()?;
    let documents: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM kb_state WHERE kb_id = $1")
        .bind(id)
        .fetch_one(e)
        .await?;
    let chunks: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM kb_chunks WHERE kb_id = $1")
        .bind(id)
        .fetch_one(e)
        .await?;
    let indexed_ms: Option<i64> =
        sqlx::query_scalar("SELECT MAX(indexed_ms) FROM kb_state WHERE kb_id = $1")
            .bind(id)
            .fetch_one(e)
            .await?;
    Ok(Status {
        last_run,
        documents,
        chunks,
        indexed_ms,
    })
}
