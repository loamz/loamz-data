//! Budgets for gateway spend (proposal 0015): of the workspace, of one person or of one endpoint, over a day, a week or a month (UTC). MLflow's own
//! budgets have only the whole install or one workspace as scope and only its global admin may write them, so the budgets people set live here and
//! are checked here, before a call is forwarded. Spend is what the rollup has counted (`usage`), so it can lag by about half a minute.

use chrono::{Datelike, Duration, TimeZone, Utc};
use sqlx::Row;

use crate::{
    governance::context::WsCtx,
    kernel::{
        error::{Error, Result},
        new_id, now_ms,
        state::App,
    },
};

#[derive(Clone, Debug)]
pub struct Budget {
    pub id: String,
    pub scope: String,
    pub target: String,
    pub amount_microusd: i64,
    pub period: String,
    pub action: String,
    pub alerted_window_ms: i64,
}

/// Start of the window containing `now_ms` and the start of the next one, in milliseconds. Pure.
#[must_use]
pub fn window(period: &str, now_ms: i64) -> (i64, i64) {
    let now = Utc
        .timestamp_millis_opt(now_ms)
        .single()
        .unwrap_or_else(Utc::now);
    let midnight = now.date_naive().and_hms_opt(0, 0, 0).unwrap_or_default();
    let start = match period {
        "week" => midnight - Duration::days(i64::from(now.weekday().num_days_from_monday())),
        "month" => midnight.with_day(1).unwrap_or(midnight),
        _ => midnight,
    };
    let end = match period {
        "week" => start + Duration::days(7),
        "month" => {
            let (y, m) = if start.month() == 12 {
                (start.year() + 1, 1)
            } else {
                (start.year(), start.month() + 1)
            };
            start
                .with_year(y)
                .and_then(|d| d.with_month(m))
                .unwrap_or(start + Duration::days(31))
        }
        _ => start + Duration::days(1),
    };
    (
        start.and_utc().timestamp_millis(),
        end.and_utc().timestamp_millis(),
    )
}

pub async fn list(app: &App, ws: &str) -> Result<Vec<Budget>> {
    let rows = sqlx::query("SELECT id, scope, target, amount_microusd, period, action, alerted_window_ms FROM gateway_budgets WHERE workspace_id = $1 ORDER BY created_ms")
        .bind(ws)
        .fetch_all(app.db.pool())
        .await?;
    rows.iter()
        .map(|r| {
            Ok(Budget {
                id: r.try_get("id")?,
                scope: r.try_get("scope")?,
                target: r.try_get("target")?,
                amount_microusd: r.try_get("amount_microusd")?,
                period: r.try_get("period")?,
                action: r.try_get("action")?,
                alerted_window_ms: r.try_get("alerted_window_ms")?,
            })
        })
        .collect()
}

/// What a budget has spent in its current window.
pub async fn spent(app: &App, ws: &str, b: &Budget, now: i64) -> Result<i64> {
    let (start, _) = window(&b.period, now);
    let (person, endpoint) = match b.scope.as_str() {
        "person" => (
            b.target
                .strip_prefix("user:")
                .unwrap_or(&b.target)
                .to_owned(),
            String::new(),
        ),
        "endpoint" => (String::new(), b.target.clone()),
        _ => (String::new(), String::new()),
    };
    let total: i64 = sqlx::query_scalar(
        "SELECT CAST(COALESCE(SUM(cost_microusd), 0) AS BIGINT) FROM gateway_calls WHERE workspace_id = $1 AND at_ms >= $2 AND ($3 = '' OR person = $3) AND ($4 = '' OR endpoint_id = $4)",
    )
    .bind(ws)
    .bind(start)
    .bind(person)
    .bind(endpoint)
    .fetch_one(app.db.pool())
    .await?;
    Ok(total)
}

/// Refuses a call when a `reject` budget that covers it is used up.
///
/// # Errors
/// `TooManyRequests` saying which budget.
pub async fn check(app: &App, c: &WsCtx, endpoint_id: &str) -> Result<()> {
    let now = now_ms();
    let me = format!("user:{}", c.identity.subject);
    for b in list(app, &c.workspace.id).await? {
        let covers = match b.scope.as_str() {
            "workspace" => true,
            "person" => b.target == me,
            "endpoint" => b.target == endpoint_id,
            _ => false,
        };
        if covers
            && b.action == "reject"
            && spent(app, &c.workspace.id, &b, now).await? >= b.amount_microusd
        {
            return Err(Error::TooManyRequests(format!(
                "the {} budget of ${:.2} for {} is used up; it resets at the start of the next {}",
                b.period,
                micro_to_usd(b.amount_microusd),
                if b.scope == "workspace" {
                    "this workspace"
                } else if b.scope == "person" {
                    "you"
                } else {
                    "this endpoint"
                },
                b.period
            )));
        }
    }
    Ok(())
}

/// Says once per window that an `alert` budget was reached (the shared notifier will carry it to a webhook or an address when it exists).
pub async fn alert_if_over(app: &App, ws: &str) -> Result<()> {
    let now = now_ms();
    for b in list(app, ws).await? {
        let (start, _) = window(&b.period, now);
        if b.action == "alert"
            && b.alerted_window_ms < start
            && spent(app, ws, &b, now).await? >= b.amount_microusd
        {
            tracing::warn!(workspace = %ws, budget = %b.id, scope = %b.scope, "gateway budget reached");
            sqlx::query("UPDATE gateway_budgets SET alerted_window_ms = $2 WHERE id = $1")
                .bind(&b.id)
                .bind(start)
                .execute(app.db.pool())
                .await?;
        }
    }
    Ok(())
}

pub async fn save(app: &App, ws: &str, id: Option<&str>, b: &Budget, by: &str) -> Result<String> {
    if let Some(id) = id {
        let done = sqlx::query("UPDATE gateway_budgets SET scope = $3, target = $4, amount_microusd = $5, period = $6, action = $7 WHERE id = $1 AND workspace_id = $2")
            .bind(id).bind(ws).bind(&b.scope).bind(&b.target).bind(b.amount_microusd).bind(&b.period).bind(&b.action)
            .execute(app.db.pool()).await?;
        if done.rows_affected() == 0 {
            return Err(Error::NotFound("not found".into()));
        }
        return Ok(id.to_owned());
    }
    let id = new_id();
    sqlx::query("INSERT INTO gateway_budgets (id, workspace_id, scope, target, amount_microusd, period, action, created_by, created_ms, alerted_window_ms) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, 0)")
        .bind(&id).bind(ws).bind(&b.scope).bind(&b.target).bind(b.amount_microusd).bind(&b.period).bind(&b.action).bind(by).bind(now_ms())
        .execute(app.db.pool()).await?;
    Ok(id)
}

pub async fn delete(app: &App, ws: &str, id: &str) -> Result<()> {
    let done = sqlx::query("DELETE FROM gateway_budgets WHERE id = $1 AND workspace_id = $2")
        .bind(id)
        .bind(ws)
        .execute(app.db.pool())
        .await?;
    if done.rows_affected() == 0 {
        return Err(Error::NotFound("not found".into()));
    }
    Ok(())
}

#[allow(clippy::cast_precision_loss)]
#[must_use]
pub fn micro_to_usd(micro: i64) -> f64 {
    micro as f64 / 1_000_000.0
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const NOV_15_2026_1452: i64 = 1_794_754_338_000;

    #[test]
    fn windows_start_at_utc_midnight_monday_and_the_first() {
        let (day, next) = window("day", NOV_15_2026_1452);
        assert_eq!(next - day, 86_400_000);
        assert_eq!(day % 86_400_000, 0);
        let (week, wnext) = window("week", NOV_15_2026_1452);
        assert_eq!(wnext - week, 7 * 86_400_000);
        assert_eq!(
            Utc.timestamp_millis_opt(week)
                .unwrap()
                .weekday()
                .num_days_from_monday(),
            0
        );
        let (month, mnext) = window("month", NOV_15_2026_1452);
        assert_eq!(Utc.timestamp_millis_opt(month).unwrap().day(), 1);
        assert_eq!(
            Utc.timestamp_millis_opt(mnext)
                .unwrap()
                .format("%Y-%m-%d")
                .to_string(),
            "2026-12-01"
        );
        // December rolls over to the next year.
        let december = Utc
            .with_ymd_and_hms(2026, 12, 15, 10, 0, 0)
            .unwrap()
            .timestamp_millis();
        let (_, dec_next) = window("month", december);
        assert_eq!(
            Utc.timestamp_millis_opt(dec_next)
                .unwrap()
                .format("%Y-%m-%d")
                .to_string(),
            "2027-01-01"
        );
    }
}
