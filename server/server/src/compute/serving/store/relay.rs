//! The short lived request queue and its run lock.

use sqlx::{Any, AnyConnection, AnyPool, Executor};

use crate::kernel::error::Result;

/// Admission, claim, response and idle stop take this lock before reading queue state.
/// Starts attach a fresh run, so the lock never conflicts with attaching a replacement.
pub async fn lock_run(
    conn: &mut AnyConnection,
    run: &str,
    now: i64,
    starting: bool,
) -> Result<bool> {
    let affected = sqlx::query(
        "UPDATE runs SET lease_until = lease_until WHERE id = $1 AND kind = 'serve' AND cancel = 0
         AND ((state = 'running' AND lease_until > $2) OR (state = 'queued' AND $3 = 1))",
    )
    .bind(run)
    .bind(now)
    .bind(i64::from(starting))
    .execute(conn)
    .await?;
    Ok(affected.rows_affected() != 0)
}

pub async fn count(conn: &mut AnyConnection, endpoint: &str, now: i64) -> Result<i64> {
    Ok(sqlx::query_scalar(
        "SELECT COUNT(*) FROM serve_requests WHERE endpoint_id = $1 AND deadline_ms > $2",
    )
    .bind(endpoint)
    .bind(now)
    .fetch_one(conn)
    .await?)
}

pub async fn insert(
    conn: &mut AnyConnection,
    endpoint: &str,
    run: &str,
    id: &str,
    body: &str,
    now: i64,
    deadline: i64,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO serve_requests (id, endpoint_id, run_id, state, request_body, created_ms, deadline_ms)
         VALUES ($1, $2, $3, 'queued', $4, $5, $6)",
    ).bind(id).bind(endpoint).bind(run).bind(body).bind(now).bind(deadline).execute(conn).await?;
    Ok(())
}

pub async fn queued<'e>(
    executor: impl Executor<'e, Database = Any>,
    run: &str,
    now: i64,
) -> Result<Option<String>> {
    Ok(sqlx::query_scalar(
        "SELECT q.id FROM serve_requests q JOIN endpoint_defs d ON d.securable_id = q.endpoint_id
         WHERE q.run_id = $1 AND d.run_id = $1 AND d.activity_ms > 0
         AND q.state = 'queued' AND q.deadline_ms > $2 ORDER BY q.created_ms, q.id LIMIT 1",
    )
    .bind(run)
    .bind(now)
    .fetch_optional(executor)
    .await?)
}

pub async fn claim(
    conn: &mut AnyConnection,
    run: &str,
    id: &str,
    now: i64,
) -> Result<Option<String>> {
    let body = sqlx::query_scalar(
        "SELECT request_body FROM serve_requests
         WHERE id = $1 AND run_id = $2 AND state = 'queued' AND deadline_ms > $3",
    )
    .bind(id)
    .bind(run)
    .bind(now)
    .fetch_optional(&mut *conn)
    .await?;
    if body.is_some() {
        let affected = sqlx::query(
            "UPDATE serve_requests SET state = 'claimed', request_body = '' WHERE id = $1",
        )
        .bind(id)
        .execute(conn)
        .await?;
        if affected.rows_affected() == 0 {
            return Ok(None);
        }
    }
    Ok(body)
}

pub async fn respond(
    conn: &mut AnyConnection,
    run: &str,
    id: &str,
    status: u16,
    body: &str,
    now: i64,
) -> Result<bool> {
    let affected = sqlx::query(
        "UPDATE serve_requests SET state = 'answered', response_status = $3, response_body = $4
         WHERE id = $1 AND run_id = $2 AND state = 'claimed' AND deadline_ms > $5",
    )
    .bind(id)
    .bind(run)
    .bind(i64::from(status))
    .bind(body)
    .bind(now)
    .execute(conn)
    .await?;
    Ok(affected.rows_affected() != 0)
}

#[derive(sqlx::FromRow)]
pub struct Reply {
    pub status: i64,
    pub body: String,
    pub deadline_ms: i64,
}

pub async fn answer(pool: &AnyPool, id: &str) -> Result<Option<Reply>> {
    Ok(sqlx::query_as(
        "SELECT response_status AS status, response_body AS body, deadline_ms FROM serve_requests WHERE id = $1",
    ).bind(id).fetch_optional(pool).await?)
}

pub async fn discard(pool: &AnyPool, id: &str) -> Result<()> {
    sqlx::query("DELETE FROM serve_requests WHERE id = $1")
        .bind(id)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn sweep(pool: &AnyPool, now: i64) -> Result<()> {
    sqlx::query("DELETE FROM serve_requests WHERE deadline_ms <= $1")
        .bind(now)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn pending<'e>(
    executor: impl Executor<'e, Database = Any>,
    run: &str,
    now: i64,
) -> Result<bool> {
    Ok(sqlx::query_scalar::<_, i64>(
        "SELECT CAST(1 AS BIGINT) FROM serve_requests WHERE run_id = $1 AND deadline_ms > $2 AND state IN ('queued', 'claimed') LIMIT 1",
    ).bind(run).bind(now).fetch_optional(executor).await?.is_some())
}

pub async fn activity(conn: &mut AnyConnection, run: &str, now: i64) -> Result<()> {
    // Zero means the runner has never said it is ready. Only the readiness heartbeat changes that.
    sqlx::query("UPDATE endpoint_defs SET activity_ms = $2 WHERE run_id = $1 AND activity_ms > 0 AND activity_ms < $2")
        .bind(run).bind(now).execute(conn).await?;
    Ok(())
}

pub async fn due<'e>(
    executor: impl Executor<'e, Database = Any>,
    endpoint: &str,
    run: &str,
    now: i64,
) -> Result<bool> {
    Ok(sqlx::query_scalar::<_, i64>(
        "SELECT CAST(1 AS BIGINT) FROM endpoint_defs WHERE securable_id = $1 AND run_id = $2
         AND idle_ms > 0 AND activity_ms > 0 AND activity_ms + idle_ms <= $3",
    )
    .bind(endpoint)
    .bind(run)
    .bind(now)
    .fetch_optional(executor)
    .await?
    .is_some())
}
