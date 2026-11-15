//! The routes of gateway usage, budgets and the list of calls (proposal 0015, contract section). Workspace admins see everyone's; a member sees
//! their own usage and calls and nothing of budgets.

use axum::{
    Json,
    body::Bytes,
    extract::{Query, State},
    http::StatusCode,
};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{budgets, endpoints::endpoints_of, usage};
use crate::{
    governance::{
        audit::{model::Who, service::Uow},
        context::WsCtx,
        orgs::model::valid_principal,
    },
    kernel::{
        error::{Error, Result},
        http::{Routes, json as body_json},
        now_ms,
        state::{App, Shared},
    },
};

fn gone() -> Error {
    Error::NotFound("not found".into())
}

fn usd(micro: i64) -> f64 {
    budgets::micro_to_usd(micro)
}

/// `None` for an admin (everyone's), the person's own id for a member.
fn only(c: &WsCtx) -> Option<&str> {
    if c.standing.is_admin() {
        None
    } else {
        Some(c.identity.subject.as_str())
    }
}

#[derive(Deserialize)]
struct UsageQuery {
    by: Option<String>,
    since_ms: Option<i64>,
    until_ms: Option<i64>,
}

async fn usage_of(
    State(app): State<Shared>,
    c: WsCtx,
    Query(q): Query<UsageQuery>,
) -> Result<Json<Value>> {
    let by = q.by.as_deref().unwrap_or("person");
    if !matches!(by, "person" | "endpoint" | "day") {
        return Err(Error::Invalid("group by person, endpoint or day".into()));
    }
    let now = now_ms();
    let rows = usage::rollup(
        &app,
        &c.workspace.id,
        by,
        q.since_ms.unwrap_or(now - 30 * 86_400_000),
        q.until_ms.unwrap_or(now + 1),
        only(&c),
    )
    .await?;
    let total = rows.iter().fold((0, 0, 0, 0), |t, r| {
        (
            t.0 + r.requests,
            t.1 + r.input_tokens,
            t.2 + r.output_tokens,
            t.3 + r.cost_microusd,
        )
    });
    let items: Vec<Value> = rows
        .iter()
        .map(|r| json!({"key": if by == "person" { format!("user:{}", r.key) } else { r.key.clone() }, "label": r.label, "requests": r.requests, "input_tokens": r.input_tokens, "output_tokens": r.output_tokens, "cost_usd": usd(r.cost_microusd)}))
        .collect();
    Ok(Json(
        json!({"items": items, "total": {"requests": total.0, "input_tokens": total.1, "output_tokens": total.2, "cost_usd": usd(total.3)}}),
    ))
}

#[derive(Deserialize)]
struct TracesQuery {
    endpoint: Option<String>,
    person: Option<String>,
    limit: Option<i64>,
}

async fn traces(
    State(app): State<Shared>,
    c: WsCtx,
    Query(q): Query<TracesQuery>,
) -> Result<Json<Value>> {
    let person = match only(&c) {
        Some(own) => Some(own.to_owned()),
        None => q
            .person
            .as_deref()
            .map(|p| p.strip_prefix("user:").unwrap_or(p).to_owned()),
    };
    let calls = usage::recent(
        &app,
        &c.workspace.id,
        q.endpoint.as_deref(),
        person.as_deref(),
        q.limit.unwrap_or(50).clamp(1, 200),
    )
    .await?;
    let items: Vec<Value> = calls
        .iter()
        .map(|k| json!({"id": k.trace_id, "endpoint": k.endpoint, "person": format!("user:{}", k.person), "at_ms": k.at_ms, "input_tokens": k.input_tokens, "output_tokens": k.output_tokens, "cost_usd": usd(k.cost_microusd), "latency_ms": k.latency_ms, "status": k.status, "mlflow_trace_id": k.trace_id}))
        .collect();
    Ok(Json(json!({"items": items})))
}

fn admin(c: &WsCtx) -> Result<()> {
    if c.standing.is_admin() {
        Ok(())
    } else {
        Err(gone())
    }
}

async fn budget_view(app: &App, ws: &str, b: &budgets::Budget) -> Result<Value> {
    let now = now_ms();
    let spent = budgets::spent(app, ws, b, now).await?;
    Ok(json!({
        "id": b.id, "scope": b.scope, "target": if b.target.is_empty() { Value::Null } else { json!(b.target) },
        "amount_usd": usd(b.amount_microusd), "period": b.period, "action": b.action,
        "spent_usd": usd(spent), "resets_ms": budgets::window(&b.period, now).1,
    }))
}

async fn list_budgets(State(app): State<Shared>, c: WsCtx) -> Result<Json<Value>> {
    admin(&c)?;
    let mut items = Vec::new();
    for b in budgets::list(&app, &c.workspace.id).await? {
        items.push(budget_view(&app, &c.workspace.id, &b).await?);
    }
    Ok(Json(json!({"items": items})))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BudgetBody {
    id: Option<String>,
    scope: String,
    target: Option<String>,
    amount_usd: f64,
    period: String,
    action: String,
}

async fn put_budget(
    State(app): State<Shared>,
    c: WsCtx,
    body: Bytes,
) -> Result<(StatusCode, Json<Value>)> {
    admin(&c)?;
    let req: BudgetBody = body_json(&body)?;
    let ws = c.workspace.id.as_str();
    if !matches!(req.period.as_str(), "day" | "week" | "month")
        || !matches!(req.action.as_str(), "alert" | "reject")
        || !req.amount_usd.is_finite()
        || req.amount_usd <= 0.0
        || req.amount_usd > 1_000_000.0
    {
        return Err(Error::Invalid("a budget has a period of day, week or month, an action of alert or reject, and an amount above 0 and up to 1,000,000 USD".into()));
    }
    let target = req.target.clone().unwrap_or_default();
    match req.scope.as_str() {
        "workspace" if target.is_empty() => {}
        "person" if target.starts_with("user:") && valid_principal(&target) => {}
        "endpoint" if endpoints_of(&app, ws).await?.iter().any(|e| e["endpoint_id"] == target.as_str()) => {}
        _ => return Err(Error::Invalid("a budget is for the workspace (no target), a person (user:<id>) or an endpoint (its id)".into())),
    }
    #[allow(clippy::cast_possible_truncation)]
    let amount_microusd = (req.amount_usd * 1_000_000.0).round() as i64;
    let budget = budgets::Budget {
        id: String::new(),
        scope: req.scope,
        target,
        amount_microusd,
        period: req.period,
        action: req.action,
        alerted_window_ms: 0,
    };
    let id = budgets::save(&app, ws, req.id.as_deref(), &budget, &c.identity.subject).await?;
    let mut uow = Uow::begin(&app).await?;
    uow.audit(
        c.org(),
        &Who::of(&c.identity),
        "gateway.budget.set",
        &format!("budget {id}"),
        "ok",
    )
    .await?;
    uow.commit().await?;
    let saved = budgets::list(&app, ws)
        .await?
        .into_iter()
        .find(|b| b.id == id)
        .ok_or_else(gone)?;
    Ok((
        if req.id.is_some() {
            StatusCode::OK
        } else {
            StatusCode::CREATED
        },
        Json(budget_view(&app, ws, &saved).await?),
    ))
}

async fn delete_budget(State(app): State<Shared>, c: WsCtx) -> Result<StatusCode> {
    admin(&c)?;
    let id = c.params.get("id").ok_or_else(gone)?.clone();
    budgets::delete(&app, &c.workspace.id, &id).await?;
    let mut uow = Uow::begin(&app).await?;
    uow.audit(
        c.org(),
        &Who::of(&c.identity),
        "gateway.budget.delete",
        &format!("budget {id}"),
        "ok",
    )
    .await?;
    uow.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[must_use]
pub fn routes() -> Routes {
    Routes::new()
        .get("/api/v1/workspaces/{ws}/gateway/usage", usage_of)
        .get("/api/v1/workspaces/{ws}/gateway/traces", traces)
        .get("/api/v1/workspaces/{ws}/gateway/budgets", list_budgets)
        .put("/api/v1/workspaces/{ws}/gateway/budgets", put_budget)
        .delete(
            "/api/v1/workspaces/{ws}/gateway/budgets/{id}",
            delete_budget,
        )
}
