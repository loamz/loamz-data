//! Call timing, outcome and byte counts without request or response contents.

use sqlx::{Any, AnyPool, Executor};

use crate::kernel::error::Result;

pub async fn begin(
    conn: &mut sqlx::AnyConnection,
    id: &str,
    endpoint: &str,
    person: &str,
    at: i64,
    deadline: i64,
    bytes: i64,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO serving_calls (id, endpoint_id, person, at_ms, deadline_ms, request_bytes)
         VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(id)
    .bind(endpoint)
    .bind(person)
    .bind(at)
    .bind(deadline)
    .bind(bytes)
    .execute(conn)
    .await?;
    Ok(())
}

pub async fn finish<'e>(
    executor: impl Executor<'e, Database = Any>,
    id: &str,
    now: i64,
    status: u16,
    response_bytes: i64,
) -> Result<()> {
    sqlx::query(
        "UPDATE serving_calls SET status = $2, response_bytes = $3,
         latency_ms = CASE WHEN at_ms < $4 THEN $4 - at_ms ELSE 0 END
         WHERE id = $1 AND status = 0",
    )
    .bind(id)
    .bind(i64::from(status))
    .bind(response_bytes)
    .bind(now)
    .execute(executor)
    .await?;
    Ok(())
}

pub async fn expire(pool: &AnyPool, now: i64) -> Result<()> {
    sqlx::query(
        "UPDATE serving_calls SET latency_ms = deadline_ms - at_ms,
         status = CASE WHEN EXISTS (
             SELECT 1 FROM serve_requests q JOIN endpoint_defs d ON d.securable_id = q.endpoint_id
             WHERE q.id = serving_calls.id AND d.run_id = q.run_id AND d.activity_ms > 0
         ) THEN 504 ELSE 503 END
         WHERE status = 0 AND deadline_ms <= $1",
    )
    .bind(now)
    .execute(pool)
    .await?;
    Ok(())
}

#[derive(sqlx::FromRow)]
pub struct Stats {
    pub last_request_ms: Option<i64>,
    pub requests_24h: i64,
    pub errors_24h: i64,
    pub p50_ms: Option<i64>,
    pub p95_ms: Option<i64>,
}

/// Nearest-rank percentiles over completed calls. Keep ranks in SQL so a busy endpoint does not load its history into memory.
pub async fn stats(pool: &AnyPool, endpoint: &str, now: i64) -> Result<Stats> {
    let since = now - 24 * 60 * 60 * 1000;
    Ok(sqlx::query_as(
        "WITH recent AS (
           SELECT status, latency_ms FROM serving_calls WHERE endpoint_id = $1 AND at_ms > $2 AND at_ms <= $3
         ), ranked AS (
           SELECT latency_ms, ROW_NUMBER() OVER (ORDER BY latency_ms) AS position,
             COUNT(*) OVER () AS total FROM recent WHERE status <> 0
         )
         SELECT (SELECT MAX(at_ms) FROM serving_calls WHERE endpoint_id = $1) AS last_request_ms,
           (SELECT COUNT(*) FROM recent) AS requests_24h,
           (SELECT COUNT(*) FROM recent WHERE status >= 400) AS errors_24h,
           MIN(CASE WHEN position * 100 >= 50 * total THEN latency_ms END) AS p50_ms,
           MIN(CASE WHEN position * 100 >= 95 * total THEN latency_ms END) AS p95_ms
         FROM ranked",
    ).bind(endpoint).bind(since).bind(now).fetch_one(pool).await?)
}
