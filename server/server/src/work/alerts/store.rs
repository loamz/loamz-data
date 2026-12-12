use sqlx::{Any, Executor, Row};

use super::model::{Alert, AlertCondition, AlertHistoryItem, NotifyConfig};
use crate::kernel::error::Result;

const COLUMNS: &str = "id, org_id, workspace_id, name, owner, sql, condition, cadence_kind, cadence, notify, state, last_checked_ms, last_state, last_value, shared, next_run_ms, last_error, created_ms, updated_ms";

fn parse_alert(r: &sqlx::any::AnyRow) -> std::result::Result<Alert, sqlx::Error> {
    let cond_str: String = r.try_get("condition")?;
    let condition: AlertCondition =
        serde_json::from_str(&cond_str).map_err(|e| sqlx::Error::Decode(Box::new(e)))?;
    let notify_str: String = r.try_get("notify")?;
    let notify: NotifyConfig =
        serde_json::from_str(&notify_str).map_err(|e| sqlx::Error::Decode(Box::new(e)))?;
    let shared_num: i64 = r.try_get("shared")?;

    Ok(Alert {
        id: r.try_get("id")?,
        org_id: r.try_get("org_id")?,
        workspace_id: r.try_get("workspace_id")?,
        name: r.try_get("name")?,
        owner: r.try_get("owner")?,
        sql: r.try_get("sql")?,
        condition,
        cadence_kind: r.try_get("cadence_kind")?,
        cadence: r.try_get("cadence")?,
        notify,
        state: r.try_get("state")?,
        last_checked_ms: r.try_get("last_checked_ms")?,
        last_state: r.try_get("last_state")?,
        last_value: r.try_get("last_value")?,
        shared: shared_num != 0,
        next_run_ms: r.try_get("next_run_ms")?,
        last_error: r.try_get("last_error")?,
        created_ms: r.try_get("created_ms")?,
        updated_ms: r.try_get("updated_ms")?,
    })
}

fn parse_history(r: &sqlx::any::AnyRow) -> std::result::Result<AlertHistoryItem, sqlx::Error> {
    let notified_num: i64 = r.try_get("notified")?;
    Ok(AlertHistoryItem {
        id: r.try_get("id")?,
        alert_id: r.try_get("alert_id")?,
        workspace_id: r.try_get("workspace_id")?,
        checked_ms: r.try_get("checked_ms")?,
        value: r.try_get("value")?,
        verdict: r.try_get("verdict")?,
        notified: notified_num != 0,
        error: r.try_get("error")?,
    })
}

pub async fn insert<'e, E: Executor<'e, Database = Any>>(e: E, a: &Alert) -> Result<()> {
    let cond_str = serde_json::to_string(&a.condition).unwrap_or_default();
    let notify_str = serde_json::to_string(&a.notify).unwrap_or_default();
    let shared_num = i64::from(a.shared);

    sqlx::query(sqlx::AssertSqlSafe(format!(
        "INSERT INTO alerts ({COLUMNS}) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19)"
    )))
    .bind(&a.id)
    .bind(&a.org_id)
    .bind(&a.workspace_id)
    .bind(&a.name)
    .bind(&a.owner)
    .bind(&a.sql)
    .bind(&cond_str)
    .bind(&a.cadence_kind)
    .bind(&a.cadence)
    .bind(&notify_str)
    .bind(&a.state)
    .bind(a.last_checked_ms)
    .bind(&a.last_state)
    .bind(&a.last_value)
    .bind(shared_num)
    .bind(a.next_run_ms)
    .bind(&a.last_error)
    .bind(a.created_ms)
    .bind(a.updated_ms)
    .execute(e)
    .await?;
    Ok(())
}

pub async fn get<'e, E: Executor<'e, Database = Any>>(
    e: E,
    workspace: &str,
    id: &str,
) -> Result<Option<Alert>> {
    let r = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM alerts WHERE workspace_id = $1 AND id = $2"
    )))
    .bind(workspace)
    .bind(id)
    .fetch_optional(e)
    .await?;
    Ok(r.as_ref().map(parse_alert).transpose()?)
}

pub async fn get_by_id<'e, E: Executor<'e, Database = Any>>(
    e: E,
    id: &str,
) -> Result<Option<Alert>> {
    let r = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM alerts WHERE id = $1"
    )))
    .bind(id)
    .fetch_optional(e)
    .await?;
    Ok(r.as_ref().map(parse_alert).transpose()?)
}

pub async fn list<'e, E: Executor<'e, Database = Any>>(
    e: E,
    workspace: &str,
) -> Result<Vec<Alert>> {
    let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM alerts WHERE workspace_id = $1 ORDER BY updated_ms DESC LIMIT 500"
    )))
    .bind(workspace)
    .fetch_all(e)
    .await?;
    rows.iter()
        .map(parse_alert)
        .collect::<std::result::Result<_, _>>()
        .map_err(Into::into)
}

pub async fn update<'e, E: Executor<'e, Database = Any>>(e: E, a: &Alert) -> Result<()> {
    let cond_str = serde_json::to_string(&a.condition).unwrap_or_default();
    let notify_str = serde_json::to_string(&a.notify).unwrap_or_default();
    let shared_num = i64::from(a.shared);

    sqlx::query(
        "UPDATE alerts SET name = $2, sql = $3, condition = $4, cadence_kind = $5, cadence = $6, \
         notify = $7, shared = $8, next_run_ms = $9, updated_ms = $10 WHERE id = $1",
    )
    .bind(&a.id)
    .bind(&a.name)
    .bind(&a.sql)
    .bind(&cond_str)
    .bind(&a.cadence_kind)
    .bind(&a.cadence)
    .bind(&notify_str)
    .bind(shared_num)
    .bind(a.next_run_ms)
    .bind(a.updated_ms)
    .execute(e)
    .await?;
    Ok(())
}

pub async fn delete<'e, E: Executor<'e, Database = Any>>(e: E, id: &str) -> Result<()> {
    sqlx::query("DELETE FROM alerts WHERE id = $1")
        .bind(id)
        .execute(e)
        .await?;
    Ok(())
}

pub async fn set_state<'e, E: Executor<'e, Database = Any>>(
    e: E,
    id: &str,
    state: &str,
    next_run_ms: i64,
    last_error: &str,
) -> Result<bool> {
    let res = sqlx::query(
        "UPDATE alerts SET state = $2, next_run_ms = $3, last_error = $4 WHERE id = $1",
    )
    .bind(id)
    .bind(state)
    .bind(next_run_ms)
    .bind(last_error)
    .execute(e)
    .await?;
    Ok(res.rows_affected() == 1)
}

pub async fn update_result<'e, E: Executor<'e, Database = Any>>(
    e: E,
    id: &str,
    last_checked_ms: i64,
    last_state: &str,
    last_value: &str,
    last_error: &str,
) -> Result<()> {
    sqlx::query(
        "UPDATE alerts SET last_checked_ms = $2, last_state = $3, last_value = $4, last_error = $5 WHERE id = $1",
    )
    .bind(id)
    .bind(last_checked_ms)
    .bind(last_state)
    .bind(last_value)
    .bind(last_error)
    .execute(e)
    .await?;
    Ok(())
}

pub async fn due_alert_ids<'e, E: Executor<'e, Database = Any>>(
    e: E,
    now: i64,
) -> Result<Vec<String>> {
    let rows = sqlx::query(
        "SELECT id FROM alerts WHERE state = 'active' AND next_run_ms <= $1 ORDER BY next_run_ms LIMIT 50",
    )
    .bind(now)
    .fetch_all(e)
    .await?;
    rows.iter()
        .map(|r| r.try_get("id").map_err(Into::into))
        .collect()
}

pub async fn advance_alert<'e, E: Executor<'e, Database = Any>>(
    e: E,
    id: &str,
    expected_next: i64,
    new_next: i64,
) -> Result<bool> {
    let res = sqlx::query("UPDATE alerts SET next_run_ms = $3 WHERE id = $1 AND next_run_ms = $2")
        .bind(id)
        .bind(expected_next)
        .bind(new_next)
        .execute(e)
        .await?;
    Ok(res.rows_affected() == 1)
}

pub async fn insert_history<'e, E: Executor<'e, Database = Any>>(
    e: E,
    h: &AlertHistoryItem,
) -> Result<()> {
    let notified_num = i64::from(h.notified);
    sqlx::query(
        "INSERT INTO alert_history (id, alert_id, workspace_id, checked_ms, value, verdict, notified, error) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
    )
    .bind(&h.id)
    .bind(&h.alert_id)
    .bind(&h.workspace_id)
    .bind(h.checked_ms)
    .bind(&h.value)
    .bind(&h.verdict)
    .bind(notified_num)
    .bind(&h.error)
    .execute(e)
    .await?;
    Ok(())
}

pub async fn history<'e, E: Executor<'e, Database = Any>>(
    e: E,
    workspace: &str,
    alert_id: &str,
) -> Result<Vec<AlertHistoryItem>> {
    let rows = sqlx::query(
        "SELECT id, alert_id, workspace_id, checked_ms, value, verdict, notified, error \
         FROM alert_history WHERE workspace_id = $1 AND alert_id = $2 ORDER BY checked_ms DESC, id DESC LIMIT 100",
    )
    .bind(workspace)
    .bind(alert_id)
    .fetch_all(e)
    .await?;
    rows.iter()
        .map(parse_history)
        .collect::<std::result::Result<_, _>>()
        .map_err(Into::into)
}
