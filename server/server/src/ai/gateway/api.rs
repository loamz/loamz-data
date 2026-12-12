//! The routes of gateway usage, budgets and the list of calls (proposal 0015, contract section). Workspace admins see everyone's; a member sees
//! their own usage and calls and nothing of budgets.

use axum::{
    Json,
    body::Bytes,
    extract::{Query, State},
    http::StatusCode,
};
use serde::{Deserialize, Serialize};
use utoipa::{OpenApi, ToSchema};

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
        openapi::Problem,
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

#[derive(Serialize, ToSchema)]
struct UsageTotal {
    requests: i64,
    input_tokens: i64,
    output_tokens: i64,
    cost_usd: f64,
}

#[derive(Serialize, ToSchema)]
struct UsageRow {
    key: String,
    label: String,
    #[serde(flatten)]
    total: UsageTotal,
}

#[derive(Serialize, ToSchema)]
struct GatewayUsage {
    items: Vec<UsageRow>,
    total: UsageTotal,
}

#[derive(Serialize, ToSchema)]
struct GatewayTrace {
    id: String,
    endpoint: String,
    person: String,
    at_ms: i64,
    input_tokens: i64,
    output_tokens: i64,
    cost_usd: f64,
    latency_ms: i64,
    status: String,
    mlflow_trace_id: String,
}

#[derive(Serialize, ToSchema)]
struct GatewayTraces {
    items: Vec<GatewayTrace>,
}

#[derive(Serialize, ToSchema)]
struct GatewayBudget {
    id: String,
    scope: String,
    #[schema(required = true)]
    target: Option<String>,
    amount_usd: f64,
    period: String,
    action: String,
    spent_usd: f64,
    resets_ms: i64,
}

#[derive(Serialize, ToSchema)]
struct GatewayBudgets {
    items: Vec<GatewayBudget>,
}

#[derive(Deserialize)]
struct UsageQuery {
    by: Option<String>,
    since_ms: Option<i64>,
    until_ms: Option<i64>,
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/gateway/usage", operation_id = "gateway_usage_of", tag = "gateway", params(("ws" = String, Path, description = "A workspace id.")),
    summary = "Gateway usage by person, endpoint or day",
    description = "Query `by` (person, endpoint, day), `since_ms`, `until_ms` (default the last 30 days). Workspace admins see everyone's; a member sees only their own. Counted once per call from MLflow's traces; cost is estimated from token counts with a price table (0 for a model with no price).",
    responses((status = 200, description = "Done", body = GatewayUsage), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"))
)]
async fn usage_of(
    State(app): State<Shared>,
    c: WsCtx,
    Query(q): Query<UsageQuery>,
) -> Result<Json<GatewayUsage>> {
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
    let items = rows
        .into_iter()
        .map(|r| UsageRow {
            key: if by == "person" {
                format!("user:{}", r.key)
            } else {
                r.key
            },
            label: r.label,
            total: UsageTotal {
                requests: r.requests,
                input_tokens: r.input_tokens,
                output_tokens: r.output_tokens,
                cost_usd: usd(r.cost_microusd),
            },
        })
        .collect();
    Ok(Json(GatewayUsage {
        items,
        total: UsageTotal {
            requests: total.0,
            input_tokens: total.1,
            output_tokens: total.2,
            cost_usd: usd(total.3),
        },
    }))
}

#[derive(Deserialize)]
struct TracesQuery {
    endpoint: Option<String>,
    person: Option<String>,
    limit: Option<i64>,
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/gateway/traces", operation_id = "gateway_traces", tag = "gateway", params(("ws" = String, Path, description = "A workspace id.")),
    summary = "The newest gateway calls",
    description = "Query `endpoint`, `person` (admins only), `limit` (up to 200). Admins see everyone's; a member only their own.",
    responses((status = 200, description = "Done", body = GatewayTraces), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"))
)]
async fn traces(
    State(app): State<Shared>,
    c: WsCtx,
    Query(q): Query<TracesQuery>,
) -> Result<Json<GatewayTraces>> {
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
    let items = calls
        .into_iter()
        .map(|k| GatewayTrace {
            id: k.trace_id.clone(),
            mlflow_trace_id: k.trace_id,
            endpoint: k.endpoint,
            person: format!("user:{}", k.person),
            at_ms: k.at_ms,
            input_tokens: k.input_tokens,
            output_tokens: k.output_tokens,
            cost_usd: usd(k.cost_microusd),
            latency_ms: k.latency_ms,
            status: k.status,
        })
        .collect();
    Ok(Json(GatewayTraces { items }))
}

fn admin(c: &WsCtx) -> Result<()> {
    if c.standing.is_admin() {
        Ok(())
    } else {
        Err(gone())
    }
}

async fn budget_view(app: &App, ws: &str, b: &budgets::Budget) -> Result<GatewayBudget> {
    let now = now_ms();
    let spent = budgets::spent(app, ws, b, now).await?;
    Ok(GatewayBudget {
        id: b.id.clone(),
        scope: b.scope.clone(),
        target: (!b.target.is_empty()).then(|| b.target.clone()),
        amount_usd: usd(b.amount_microusd),
        period: b.period.clone(),
        action: b.action.clone(),
        spent_usd: usd(spent),
        resets_ms: budgets::window(&b.period, now).1,
    })
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/gateway/budgets", operation_id = "gateway_list_budgets", tag = "gateway", params(("ws" = String, Path, description = "A workspace id.")),
    summary = "Budgets with what each has spent (workspace admins)",
    responses((status = 200, description = "Done", body = GatewayBudgets), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"))
)]
async fn list_budgets(State(app): State<Shared>, c: WsCtx) -> Result<Json<GatewayBudgets>> {
    admin(&c)?;
    let mut items = Vec::new();
    for b in budgets::list(&app, &c.workspace.id).await? {
        items.push(budget_view(&app, &c.workspace.id, &b).await?);
    }
    Ok(Json(GatewayBudgets { items }))
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct BudgetBody {
    id: Option<String>,
    scope: String,
    target: Option<String>,
    amount_usd: f64,
    period: String,
    action: String,
}

#[utoipa::path(
    put, path = "/api/v1/workspaces/{ws}/gateway/budgets", operation_id = "gateway_put_budget", tag = "gateway", params(("ws" = String, Path, description = "A workspace id.")), request_body = BudgetBody,
    summary = "Create a budget, or replace it when `id` is given (workspace admins)",
    description = "`{id?, scope: workspace|person|endpoint, target (user:<id> or an endpoint id), amount_usd, period: day|week|month, action: alert|reject}`. Spend is what the rollup counted, so it can lag about half a minute; `reject` answers 429 once the window's spend reaches the amount.",
    responses((status = 201, description = "Done", body = GatewayBudget), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"), (status = 200, description = "Budget updated.", body = GatewayBudget))
)]
async fn put_budget(
    State(app): State<Shared>,
    c: WsCtx,
    body: Bytes,
) -> Result<(StatusCode, Json<GatewayBudget>)> {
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

#[utoipa::path(
    delete, path = "/api/v1/workspaces/{ws}/gateway/budgets/{id}", operation_id = "gateway_delete_budget", tag = "gateway", params(("ws" = String, Path, description = "A workspace id."), ("id" = String, Path)),
    summary = "Delete a budget (workspace admins)",
    responses((status = 204, description = "Done"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"))
)]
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

/// This area's part of the `OpenAPI` document.
#[derive(OpenApi)]
#[openapi(
    paths(usage_of, traces, list_budgets, put_budget, delete_budget),
    components(schemas(Problem))
)]
pub struct Doc;
