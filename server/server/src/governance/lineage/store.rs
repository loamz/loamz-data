use sqlx::{Any, Executor, Row};

use crate::kernel::error::Result;

#[allow(dead_code)]
pub struct StoredEdge {
    pub id: String,
    pub workspace_id: String,
    pub src_kind: String,
    pub src_id: String,
    pub dst_kind: String,
    pub dst_id: String,
    pub via_kind: String,
    pub via_id: String,
    pub via_name: String,
    pub run_id: String,
    pub at_ms: i64,
    pub count: i64,
}

fn row(r: &sqlx::any::AnyRow) -> std::result::Result<StoredEdge, sqlx::Error> {
    Ok(StoredEdge {
        id: r.try_get("id")?,
        workspace_id: r.try_get("workspace_id")?,
        src_kind: r.try_get("src_kind")?,
        src_id: r.try_get("src_id")?,
        dst_kind: r.try_get("dst_kind")?,
        dst_id: r.try_get("dst_id")?,
        via_kind: r.try_get("via_kind")?,
        via_id: r.try_get("via_id")?,
        via_name: r.try_get("via_name")?,
        run_id: r.try_get("run_id")?,
        at_ms: r.try_get("at_ms")?,
        count: r.try_get("count")?,
    })
}

#[allow(clippy::too_many_arguments)]
pub async fn upsert<'e, E: Executor<'e, Database = Any>>(
    e: E,
    id: &str,
    workspace_id: &str,
    src_kind: &str,
    src_id: &str,
    dst_kind: &str,
    dst_id: &str,
    via_kind: &str,
    via_id: &str,
    via_name: &str,
    run_id: &str,
    at_ms: i64,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO lineage_edges (id, workspace_id, src_kind, src_id, dst_kind, dst_id, via_kind, via_id, via_name, run_id, at_ms, count) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, 1) \
         ON CONFLICT (workspace_id, src_id, dst_id, via_kind, via_id) \
         DO UPDATE SET count = lineage_edges.count + 1, at_ms = excluded.at_ms, run_id = excluded.run_id, via_name = excluded.via_name"
    )
    .bind(id)
    .bind(workspace_id)
    .bind(src_kind)
    .bind(src_id)
    .bind(dst_kind)
    .bind(dst_id)
    .bind(via_kind)
    .bind(via_id)
    .bind(via_name)
    .bind(run_id)
    .bind(at_ms)
    .execute(e)
    .await?;
    Ok(())
}

pub async fn delete_for_securable<'e, E: Executor<'e, Database = Any>>(
    e: E,
    securable_id: &str,
) -> Result<()> {
    sqlx::query("DELETE FROM lineage_edges WHERE src_id = $1 OR dst_id = $1 OR via_id = $1")
        .bind(securable_id)
        .execute(e)
        .await?;
    Ok(())
}

pub async fn edges_from_src<'e, E: Executor<'e, Database = Any>>(
    e: E,
    workspace_id: &str,
    src_id: &str,
) -> Result<Vec<StoredEdge>> {
    let rows = sqlx::query(
        "SELECT id, workspace_id, src_kind, src_id, dst_kind, dst_id, via_kind, via_id, via_name, run_id, at_ms, count \
         FROM lineage_edges WHERE workspace_id = $1 AND src_id = $2"
    )
    .bind(workspace_id)
    .bind(src_id)
    .fetch_all(e)
    .await?;
    rows.iter()
        .map(row)
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(Into::into)
}

pub async fn edges_to_dst<'e, E: Executor<'e, Database = Any>>(
    e: E,
    workspace_id: &str,
    dst_id: &str,
) -> Result<Vec<StoredEdge>> {
    let rows = sqlx::query(
        "SELECT id, workspace_id, src_kind, src_id, dst_kind, dst_id, via_kind, via_id, via_name, run_id, at_ms, count \
         FROM lineage_edges WHERE workspace_id = $1 AND dst_id = $2"
    )
    .bind(workspace_id)
    .bind(dst_id)
    .fetch_all(e)
    .await?;
    rows.iter()
        .map(row)
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(Into::into)
}

pub async fn securable_name<'e, E: Executor<'e, Database = Any>>(
    e: E,
    id: &str,
) -> Result<Option<String>> {
    Ok(
        sqlx::query_scalar("SELECT name FROM securables WHERE id = $1")
            .bind(id)
            .fetch_optional(e)
            .await?,
    )
}
