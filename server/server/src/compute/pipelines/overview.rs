//! Overview service and routes for pipelines (proposal 0014 addendum):
//! list pipelines with summary status, list runs with step instances and loamz run ids,
//! trigger, cancel, retry steps, pause, and resume.
//!
//! Calls Airflow at `app.airflow_url` with the caller's short token minted via `token::token_for`.
//! Enforces `service::access` so callers see only what they are granted; reads require `SELECT`,
//! writes require `EXECUTE`, and each change is audited in one `Uow`.

#![allow(
    clippy::too_many_lines,
    clippy::cast_possible_truncation,
    clippy::collapsible_if
)]

use std::collections::HashMap;
use std::sync::OnceLock;

use axum::{
    Json,
    body::Bytes,
    extract::{Query, State},
    http::{StatusCode, header},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::Row;
use utoipa::{OpenApi, ToSchema};

use super::{
    model::{dag_id, resolve_params},
    service, token,
};
use crate::{
    governance::{
        audit::{model::Who, service::Uow},
        catalogs::service as catalogs,
        context::WsCtx,
        iam::service as iam,
    },
    kernel::{
        authz::Privilege,
        error::{Error, Result},
        http::{Routes, json as body_json},
        openapi::Problem,
        state::Shared,
    },
};

fn http() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap_or_default()
    })
}

fn parse_ms(s: Option<&str>) -> Option<i64> {
    s.and_then(|t| {
        chrono::DateTime::parse_from_rfc3339(t)
            .ok()
            .map(|dt| dt.timestamp_millis())
    })
}

fn map_task_state(s: Option<&str>) -> &'static str {
    match s {
        Some(
            "scheduled" | "queued" | "deferred" | "awaiting_input" | "up_for_retry"
            | "up_for_reschedule",
        ) => "queued",
        Some("running" | "restarting") => "running",
        Some("success") => "success",
        Some("failed") => "failed",
        Some("upstream_failed") => "upstream_failed",
        Some("skipped") => "skipped",
        _ => "none",
    }
}

fn map_trigger(run_type: Option<&str>, triggered_by: Option<&str>) -> &'static str {
    if run_type == Some("backfill") {
        "backfill"
    } else if run_type == Some("scheduled") || triggered_by == Some("timetable") {
        "schedule"
    } else if triggered_by == Some("rest_api") {
        "api"
    } else {
        "manual"
    }
}

/// How many of a pipeline's newest runs the list shows as dots.
const RECENT_RUNS: usize = 5;

#[derive(Clone, Debug, Serialize, ToSchema)]
pub struct LastRunSummary {
    pub id: String,
    pub state: String,
    pub started_ms: Option<i64>,
    pub duration_ms: Option<i64>,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
pub struct PipelineSummaryItem {
    pub id: String,
    pub name: String,
    pub path: String,
    pub description: String,
    pub owner: String,
    pub schedule: Option<String>,
    /// `starting` (Airflow has not read the pipeline's file yet), `active` or `paused`.
    pub state: &'static str,
    pub paused: bool,
    pub steps: usize,
    pub tags: Vec<String>,
    pub last_run: Option<LastRunSummary>,
    /// The states of the newest runs (`success`, `failed`, `running`, `queued`), newest first, for the dots in the list.
    pub recent_runs: Vec<String>,
    /// How many of its runs failed in the last 24 hours, however it went since.
    pub failed_runs_24h: usize,
    pub next_run_ms: Option<i64>,
}

/// The counts above the list, over every pipeline the caller can see.
#[derive(Default, Serialize, ToSchema)]
pub struct ListSummary {
    pub total: usize,
    pub paused: usize,
    pub starting: usize,
    /// Pipelines whose newest run is running or queued.
    pub running: usize,
    /// Pipelines with at least one failed run in the last 24 hours, and how many such runs.
    pub failed_pipelines_24h: usize,
    pub failed_runs_24h: usize,
}

#[derive(Deserialize)]
pub struct ListPipelinesParams {
    pub q: Option<String>,
    pub state: Option<String>,
    pub limit: Option<usize>,
}

#[derive(Serialize, ToSchema)]
struct Pipelines {
    items: Vec<PipelineSummaryItem>,
    summary: ListSummary,
}

#[derive(Serialize, ToSchema)]
struct PipelineRuns {
    items: Vec<PipelineRunItem>,
}

#[derive(Serialize, ToSchema)]
pub struct PipelineTriggered {
    id: String,
}

#[derive(Serialize, ToSchema)]
struct Backfill {
    #[serde(skip_serializing_if = "Option::is_none")]
    id: Option<Value>,
    runs: usize,
}

/// Lists pipelines in a workspace that the caller has SELECT on, with their summary and Airflow run status.
#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/pipelines", operation_id = "pipelines_list_pipelines", tag = "pipelines",
    summary = "List pipelines in a workspace with their overview status",
    description = "Each item has `state`: `starting` (made, and Airflow has not read its file yet: a few seconds), `active` or `paused`; `paused` stays as a boolean. `tags` are the definition's labels (at most 10, each 1 to 40 of a-z, 0-9, `-_.:`); `failed_runs_24h` counts its runs that failed in the last 24 hours; `recent_runs` is the states of its newest five runs, newest first (`success`, `failed`, `running`, `queued`), for the dots. `?state=` takes `starting`, `active`, `paused` or a last run state. A pipeline is active from the moment it is made. The answer also has `summary` over every pipeline the caller can see, whatever the filters: `total`, `paused`, `starting`, `running` (newest run running or queued), `failed_pipelines_24h` and `failed_runs_24h` (runs that failed in the last 24 hours).",
    responses((status = 200, description = "Pipelines list", body = Pipelines))
)]
async fn list_pipelines(
    State(app): State<Shared>,
    ctx: WsCtx,
    Query(params): Query<ListPipelinesParams>,
) -> Result<Json<Pipelines>> {
    let ws = &ctx.workspace.id;
    let pool = app.db.pool();

    // Fetch active pipelines in this workspace with their catalog hierarchy
    let rows = sqlx::query(
        "SELECT p.id, p.name, p.owner, p.description, \
                s.name as schema_name, c.name as catalog_name, \
                d.body as def_body \
         FROM securables p \
         JOIN securables s ON s.id = p.parent_id AND s.state = 'active' \
         JOIN securables c ON c.id = s.parent_id AND c.state = 'active' \
         LEFT JOIN pipeline_defs d ON d.securable_id = p.id \
         WHERE p.workspace_id = $1 AND p.kind = 'pipeline' AND p.state = 'active' \
         ORDER BY p.name ASC",
    )
    .bind(ws)
    .fetch_all(pool)
    .await?;

    let mut visible = Vec::new();
    let mut tags: HashMap<String, Vec<String>> = HashMap::new();
    for row in rows {
        let id: String = row.try_get("id")?;
        let Ok((_, target)) = catalogs::target_in(&app, ws, ctx.org(), &id).await else {
            continue;
        };
        if !iam::may(
            &app,
            &ctx.identity,
            ctx.org(),
            &ctx.sides,
            Privilege::Select,
            &target,
        )
        .await?
        {
            continue;
        }
        let name: String = row.try_get("name")?;
        let owner: String = row.try_get("owner")?;
        let description: Option<String> = row.try_get("description")?;
        let schema_name: String = row.try_get("schema_name")?;
        let catalog_name: String = row.try_get("catalog_name")?;
        let def_body: Option<String> = row.try_get("def_body")?;
        let definition: Option<super::model::Definition> = def_body
            .as_deref()
            .and_then(|b| serde_json::from_str(b).ok());

        let schedule = definition.as_ref().and_then(|d| d.schedule.clone());
        let steps = definition.as_ref().map_or(0, |d| d.steps.len());
        let path = format!("{catalog_name}.{schema_name}.{name}");
        if let Some(d) = &definition {
            tags.insert(id.clone(), d.tags.clone());
        }

        visible.push((
            id,
            name,
            path,
            description.unwrap_or_default(),
            owner,
            schedule,
            steps,
        ));
    }

    // Call Airflow if configured to get DAG state and latest run
    let mut airflow_dags: HashMap<String, (bool, Option<i64>)> = HashMap::new();
    let mut airflow_runs: HashMap<String, LastRunSummary> = HashMap::new();
    let mut dags_read = false;
    let mut recent: HashMap<String, Vec<String>> = HashMap::new();
    // Per pipeline: runs that failed in the last 24 hours, for the summary above the list.
    let mut failed_day: HashMap<String, usize> = HashMap::new();
    let day_ago_ms = chrono::Utc::now().timestamp_millis() - 24 * 3600 * 1000;

    if let Some(airflow_url) = app.airflow_url.as_deref() {
        let base = airflow_url.trim_end_matches('/');
        if let Ok(token) = token::token_for(&app, &ctx).await {
            // Fetch DAGs list
            if let Ok(resp) = http()
                .get(format!("{base}/api/v2/dags"))
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .header(header::ACCEPT, "application/json")
                .send()
                .await
                && resp.status().is_success()
            {
                if let Ok(data) = resp.json::<Value>().await
                    && let Some(dags) = data["dags"].as_array()
                {
                    dags_read = true;
                    for d in dags {
                        if let Some(did) = d["dag_id"].as_str() {
                            let paused = d["is_paused"].as_bool().unwrap_or(false);
                            let next_run = parse_ms(d["next_dagrun_run_after"].as_str())
                                .or_else(|| parse_ms(d["next_dagrun_logical_date"].as_str()));
                            airflow_dags.insert(did.to_owned(), (paused, next_run));
                        }
                    }
                }
            }

            // Fetch latest runs across DAGs
            if let Ok(resp) = http()
                .get(format!(
                    "{base}/api/v2/dags/~/dagRuns?order_by=-id&limit=500"
                ))
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .header(header::ACCEPT, "application/json")
                .send()
                .await
                && resp.status().is_success()
            {
                if let Ok(data) = resp.json::<Value>().await
                    && let Some(runs) = data["dag_runs"].as_array()
                {
                    for r in runs {
                        // The newest few of each pipeline, for the dots in the list.
                        if let Some(did) = r["dag_id"].as_str() {
                            let kept = recent.entry(did.to_owned()).or_default();
                            if kept.len() < RECENT_RUNS {
                                kept.push(r["state"].as_str().unwrap_or("queued").to_owned());
                            }
                            let when = parse_ms(r["start_date"].as_str())
                                .or_else(|| parse_ms(r["run_after"].as_str()));
                            if r["state"].as_str() == Some("failed")
                                && when.is_some_and(|t| t >= day_ago_ms)
                            {
                                *failed_day.entry(did.to_owned()).or_default() += 1;
                            }
                        }
                        if let Some(did) = r["dag_id"].as_str()
                            && !airflow_runs.contains_key(did)
                            && let Some(rid) = r["dag_run_id"].as_str()
                        {
                            let state = r["state"].as_str().unwrap_or("queued").to_owned();
                            let started_ms = parse_ms(r["start_date"].as_str());
                            let duration_ms = r["duration"]
                                .as_f64()
                                .map(|d| (d * 1000.0) as i64)
                                .or_else(|| {
                                    let end_ms = parse_ms(r["end_date"].as_str())?;
                                    let start_ms = started_ms?;
                                    Some(end_ms - start_ms)
                                });
                            airflow_runs.insert(
                                did.to_owned(),
                                LastRunSummary {
                                    id: rid.to_owned(),
                                    state,
                                    started_ms,
                                    duration_ms,
                                },
                            );
                        }
                    }
                }
            }
        }
    }

    // The counts cover every pipeline the caller can see, whatever the filters below.
    let mut summary = ListSummary::default();
    for (id, ..) in &visible {
        let dag = dag_id(id);
        summary.total += 1;
        match airflow_dags.get(&dag) {
            Some((true, _)) => summary.paused += 1,
            None if dags_read => summary.starting += 1,
            _ => {}
        }
        if airflow_runs
            .get(&dag)
            .is_some_and(|r| matches!(r.state.as_str(), "running" | "queued"))
        {
            summary.running += 1;
        }
        let failed = failed_day.get(&dag).copied().unwrap_or(0);
        if failed > 0 {
            summary.failed_pipelines_24h += 1;
            summary.failed_runs_24h += failed;
        }
    }

    let mut items = Vec::new();
    for (id, name, path, desc, owner, schedule, steps) in visible {
        let dag = dag_id(&id);
        // A pipeline Airflow has not read yet is starting; when Airflow could not be asked at all nothing is claimed about it.
        let known = airflow_dags.get(&dag).copied();
        let (paused, next_run_ms) = known.unwrap_or((false, None));
        let state = if known.is_none() && dags_read {
            "starting"
        } else if paused {
            "paused"
        } else {
            "active"
        };
        let last_run = airflow_runs.get(&dag).cloned();

        // Filter by q
        if let Some(q) = params.q.as_deref().filter(|s| !s.is_empty()) {
            let q_lower = q.to_lowercase();
            if !name.to_lowercase().contains(&q_lower)
                && !path.to_lowercase().contains(&q_lower)
                && !desc.to_lowercase().contains(&q_lower)
            {
                continue;
            }
        }

        // Filter by state
        if let Some(st) = params.state.as_deref().filter(|s| !s.is_empty()) {
            let st_lower = st.to_lowercase();
            if matches!(st_lower.as_str(), "paused" | "active" | "starting") {
                if state != st_lower {
                    continue;
                }
            } else if let Some(lr) = &last_run {
                if lr.state.to_lowercase() != st_lower {
                    continue;
                }
            } else {
                continue;
            }
        }

        let tags = tags.remove(&id).unwrap_or_default();
        items.push(PipelineSummaryItem {
            id,
            name,
            path,
            description: desc,
            owner,
            schedule,
            state,
            paused,
            steps,
            tags,
            last_run,
            recent_runs: recent.get(&dag).cloned().unwrap_or_default(),
            failed_runs_24h: failed_day.get(&dag).copied().unwrap_or(0),
            next_run_ms,
        });
    }

    if let Some(limit) = params.limit {
        items.truncate(limit);
    }

    Ok(Json(Pipelines { items, summary }))
}

#[derive(Clone, Debug, Serialize, ToSchema)]
pub struct StepRunItem {
    pub id: String,
    pub state: String,
    pub loamz_run_id: Option<String>,
    pub tries: u64,
    pub started_ms: Option<i64>,
    pub finished_ms: Option<i64>,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
pub struct PipelineRunItem {
    pub id: String,
    pub state: String,
    pub trigger: String,
    pub started_ms: Option<i64>,
    pub finished_ms: Option<i64>,
    pub duration_ms: Option<i64>,
    /// The values the run was started with (empty for a scheduled run, which uses the defaults).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub params: Option<Value>,
    pub steps: Vec<StepRunItem>,
}

#[derive(Deserialize)]
pub struct ListRunsParams {
    pub limit: Option<usize>,
    pub before_ms: Option<i64>,
}

/// Lists runs of a pipeline with their steps and linked Loamz run ids. Needs SELECT.
#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/pipelines/{id}/runs", operation_id = "pipelines_list_pipeline_runs", tag = "pipelines",
    summary = "List runs of a pipeline with step details",
    responses((status = 200, description = "Pipeline runs", body = PipelineRuns))
)]
async fn list_pipeline_runs(
    State(app): State<Shared>,
    ctx: WsCtx,
    Query(params): Query<ListRunsParams>,
) -> Result<Json<PipelineRuns>> {
    let id = ctx
        .params
        .get("id")
        .ok_or_else(|| Error::NotFound("not found".into()))?;

    // Requires SELECT
    let (entry, _def) = service::get(&app, &ctx, id).await?;

    let airflow_url = app
        .airflow_url
        .as_deref()
        .ok_or_else(|| Error::Unavailable("pipelines are not set up on this server".into()))?;
    let base = airflow_url.trim_end_matches('/');
    let token = token::token_for(&app, &ctx).await?;
    let dag = dag_id(&entry.id);

    let limit = params.limit.unwrap_or(30).min(100);

    // Fetch DAG runs from Airflow
    let resp = http()
        .get(format!(
            "{base}/api/v2/dags/{dag}/dagRuns?order_by=-id&limit={limit}"
        ))
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .header(header::ACCEPT, "application/json")
        .send()
        .await
        .map_err(|e| Error::Unavailable(format!("could not reach Airflow: {e}")))?;

    // A pipeline Airflow has not read yet (it answers 404, or 403 for a Dag nobody may read yet) has no runs: it is starting.
    if matches!(
        resp.status(),
        reqwest::StatusCode::NOT_FOUND | reqwest::StatusCode::FORBIDDEN
    ) {
        return Ok(Json(PipelineRuns { items: vec![] }));
    }
    if !resp.status().is_success() {
        tracing::warn!(
            status = resp.status().as_u16(),
            "Airflow did not list the runs"
        );
        return Err(Error::Unavailable(
            "Airflow could not list the runs; try again".into(),
        ));
    }

    let runs_data: Value = resp
        .json()
        .await
        .map_err(|e| Error::Internal(format!("invalid Airflow JSON: {e}")))?;
    let raw_runs = runs_data["dag_runs"]
        .as_array()
        .cloned()
        .unwrap_or_default();

    // Query recorded loamz runs for this pipeline
    let step_runs_rows = sqlx::query(
        "SELECT run_key, run_id FROM pipeline_step_runs WHERE pipeline_id = $1 ORDER BY created_ms ASC",
    )
    .bind(&entry.id)
    .fetch_all(app.db.pool())
    .await?;

    // Map: (dag_run_id, step_id, try_number) -> loamz_run_id and fallback (dag_run_id, step_id) -> loamz_run_id
    let mut step_runs_exact: HashMap<(String, String, u64), String> = HashMap::new();
    let mut step_runs_latest: HashMap<(String, String), String> = HashMap::new();
    for row in step_runs_rows {
        let key: String = row.try_get("run_key")?;
        let run_id: String = row.try_get("run_id")?;
        let parts: Vec<&str> = key.rsplitn(3, ':').collect();
        if parts.len() == 3 {
            let try_num = parts[0].parse::<u64>().unwrap_or(1);
            let step_id = parts[1].to_owned();
            let dag_run_id = parts[2].to_owned();
            step_runs_exact.insert(
                (dag_run_id.clone(), step_id.clone(), try_num),
                run_id.clone(),
            );
            step_runs_latest.insert((dag_run_id, step_id), run_id);
        }
    }

    let mut items = Vec::new();
    for r in raw_runs {
        let dag_run_id = r["dag_run_id"].as_str().unwrap_or_default().to_owned();
        let state = r["state"].as_str().unwrap_or("queued").to_owned();
        let trigger = map_trigger(r["run_type"].as_str(), r["triggered_by"].as_str()).to_owned();
        let started_ms = parse_ms(r["start_date"].as_str());
        let finished_ms = parse_ms(r["end_date"].as_str());
        let duration_ms = r["duration"]
            .as_f64()
            .map(|d| (d * 1000.0) as i64)
            .or_else(|| {
                let start = started_ms?;
                let end = finished_ms?;
                Some(end - start)
            });

        // Filter by before_ms
        if let Some(before) = params.before_ms {
            if let Some(s) = started_ms {
                if s >= before {
                    continue;
                }
            }
        }

        // Fetch task instances for this run
        let mut steps = Vec::new();
        let ti_resp = http()
            .get(format!(
                "{base}/api/v2/dags/{dag}/dagRuns/{dag_run_id}/taskInstances"
            ))
            .header(header::AUTHORIZATION, format!("Bearer {token}"))
            .header(header::ACCEPT, "application/json")
            .send()
            .await;

        if let Ok(ti_res) = ti_resp
            && ti_res.status().is_success()
            && let Ok(ti_data) = ti_res.json::<Value>().await
            && let Some(tis) = ti_data["task_instances"].as_array()
        {
            for ti in tis {
                let step_id = ti["task_id"].as_str().unwrap_or_default().to_owned();
                let tries = ti["try_number"].as_u64().unwrap_or(0);
                let step_state = map_task_state(ti["state"].as_str()).to_owned();
                let ti_start = parse_ms(ti["start_date"].as_str());
                let ti_end = parse_ms(ti["end_date"].as_str());

                let loamz_run_id = step_runs_exact
                    .get(&(dag_run_id.clone(), step_id.clone(), tries))
                    .or_else(|| step_runs_latest.get(&(dag_run_id.clone(), step_id.clone())))
                    .cloned();

                steps.push(StepRunItem {
                    id: step_id,
                    state: step_state,
                    loamz_run_id,
                    tries,
                    started_ms: ti_start,
                    finished_ms: ti_end,
                });
            }
        }

        items.push(PipelineRunItem {
            id: dag_run_id,
            state,
            trigger,
            started_ms,
            finished_ms,
            duration_ms,
            params: r["conf"]["params"]
                .as_object()
                .filter(|p| !p.is_empty())
                .map(|p| Value::Object(p.clone())),
            steps,
        });
    }

    Ok(Json(PipelineRuns { items }))
}

/// Triggers a pipeline run. Needs EXECUTE. Unpauses nothing; returns 409 if paused.
#[utoipa::path(
    post, path = "/api/v1/workspaces/{ws}/pipelines/{id}/runs", operation_id = "pipelines_trigger_pipeline", tag = "pipelines", request_body = Option<RunRequest>,
    summary = "Trigger a pipeline run",
    description = "Needs EXECUTE. The body may give `params` (`{\"params\": {\"day\": \"2026-11-28\"}}`); every parameter without a default must be given, and values are checked against their types (400 says which). Runs started this way have trigger `api`.",
    responses((status = 202, description = "Run triggered", body = PipelineTriggered), (status = 400, description = "A parameter is missing", body = Problem, content_type = "application/problem+json"), (status = 409, description = "The pipeline is paused, or is starting (Airflow has not read it yet; try again in a few seconds). The `detail` says which.", body = Problem, content_type = "application/problem+json"))
)]
async fn trigger_pipeline(
    State(app): State<Shared>,
    ctx: WsCtx,
    body: Bytes,
) -> Result<(StatusCode, Json<PipelineTriggered>)> {
    let id = ctx
        .params
        .get("id")
        .ok_or_else(|| Error::NotFound("not found".into()))?;
    let request: RunRequest = if body.is_empty() {
        RunRequest::default()
    } else {
        body_json(&body)?
    };
    Ok((
        StatusCode::ACCEPTED,
        Json(run_with(&app, &ctx, id, &request.params).await?),
    ))
}

#[derive(Default, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct RunRequest {
    #[serde(default)]
    params: serde_json::Map<String, Value>,
}

/// Shared pipeline trigger for workspace API clients. Requires SELECT and EXECUTE.
pub async fn run(app: &Shared, ctx: &WsCtx, id: &str) -> Result<PipelineTriggered> {
    run_with(app, ctx, id, &serde_json::Map::new()).await
}

/// The same with values for the pipeline's parameters (checked against their types; those without a default must be given).
///
/// # Errors
/// As `run`, and a parameter that is missing, unknown or of the wrong type.
pub async fn run_with(
    app: &Shared,
    ctx: &WsCtx,
    id: &str,
    given: &serde_json::Map<String, Value>,
) -> Result<PipelineTriggered> {
    // Requires SELECT (404 if not visible) then EXECUTE
    let (_entry, def) = service::get(app, ctx, id).await?;
    let values = resolve_params(&def, given).map_err(Error::Invalid)?;
    let (_, target) = catalogs::target_in(app, &ctx.workspace.id, ctx.org(), id).await?;
    iam::require(
        app,
        &ctx.identity,
        ctx.org(),
        &ctx.sides,
        Privilege::Execute,
        &target,
    )
    .await?;

    let airflow_url = app
        .airflow_url
        .as_deref()
        .ok_or_else(|| Error::Unavailable("pipelines are not set up on this server".into()))?;
    let base = airflow_url.trim_end_matches('/');
    let token = token::token_for(app, ctx).await?;
    let dag = dag_id(id);

    // Check if paused
    let dag_resp = http()
        .get(format!("{base}/api/v2/dags/{dag}"))
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .header(header::ACCEPT, "application/json")
        .send()
        .await
        .map_err(|e| Error::Unavailable(format!("could not reach Airflow: {e}")))?;

    // The file was written when the pipeline was made; Airflow reads it within seconds. Until then it knows no such Dag.
    // (Its access manager answers 403, not 404, for a Dag it has not read: the grants were checked here already.)
    if matches!(
        dag_resp.status(),
        reqwest::StatusCode::NOT_FOUND | reqwest::StatusCode::FORBIDDEN
    ) {
        return Err(Error::Conflict(
            "the pipeline is starting: Airflow has not read it yet, try again in a few seconds"
                .into(),
        ));
    }
    if !dag_resp.status().is_success() {
        let code = dag_resp.status().as_u16();
        tracing::warn!(status = code, "Airflow could not give a pipeline's state");
        return Err(Error::Unavailable(format!(
            "Airflow could not be asked about the pipeline (it answered {code}); try again in a moment"
        )));
    }

    let dag_info: Value = dag_resp
        .json()
        .await
        .map_err(|e| Error::Internal(format!("invalid Airflow JSON: {e}")))?;
    if dag_info["is_paused"].as_bool().unwrap_or(false) {
        return Err(Error::Conflict("the pipeline is paused".into()));
    }

    // Trigger run in Airflow
    let trigger_resp = http()
        .post(format!("{base}/api/v2/dags/{dag}/dagRuns"))
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::ACCEPT, "application/json")
        .json(&json!({ "logical_date": null, "conf": { "params": values } }))
        .send()
        .await
        .map_err(|e| Error::Unavailable(format!("could not trigger Airflow dag: {e}")))?;

    if !trigger_resp.status().is_success() {
        let code = trigger_resp.status().as_u16();
        let body = trigger_resp.text().await.unwrap_or_default();
        return Err(Error::Internal(format!(
            "Airflow trigger error {code}: {body}"
        )));
    }

    let run_data: Value = trigger_resp
        .json()
        .await
        .map_err(|e| Error::Internal(format!("invalid Airflow JSON: {e}")))?;
    let run_id = run_data["dag_run_id"]
        .as_str()
        .ok_or_else(|| Error::Internal("Airflow did not return a dag_run_id".into()))?;

    // Audit change
    let mut uow = Uow::begin(app).await?;
    uow.audit(
        ctx.org(),
        &Who::of(&ctx.identity),
        "pipeline.run",
        &format!("pipeline {id}"),
        "ok",
    )
    .await?;
    uow.commit().await?;

    Ok(PipelineTriggered {
        id: run_id.to_owned(),
    })
}

/// Cancels a running pipeline run. Needs EXECUTE.
#[utoipa::path(
    post, path = "/api/v1/workspaces/{ws}/pipelines/{id}/runs/{run}/cancel", operation_id = "pipelines_cancel_pipeline_run", tag = "pipelines",
    summary = "Cancel a pipeline run",
    responses((status = 204, description = "Run cancelled"))
)]
async fn cancel_pipeline_run(State(app): State<Shared>, ctx: WsCtx) -> Result<StatusCode> {
    let id = ctx
        .params
        .get("id")
        .ok_or_else(|| Error::NotFound("not found".into()))?;
    let run = ctx
        .params
        .get("run")
        .ok_or_else(|| Error::NotFound("not found".into()))?;

    let (_entry, _def) = service::get(&app, &ctx, id).await?;
    let (_, target) = catalogs::target_in(&app, &ctx.workspace.id, ctx.org(), id).await?;
    iam::require(
        &app,
        &ctx.identity,
        ctx.org(),
        &ctx.sides,
        Privilege::Execute,
        &target,
    )
    .await?;

    let airflow_url = app
        .airflow_url
        .as_deref()
        .ok_or_else(|| Error::Unavailable("pipelines are not set up on this server".into()))?;
    let base = airflow_url.trim_end_matches('/');
    let token = token::token_for(&app, &ctx).await?;
    let dag = dag_id(id);

    let patch_resp = http()
        .patch(format!("{base}/api/v2/dags/{dag}/dagRuns/{run}"))
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::ACCEPT, "application/json")
        .json(&json!({ "state": "failed" }))
        .send()
        .await
        .map_err(|e| Error::Unavailable(format!("could not reach Airflow: {e}")))?;

    if patch_resp.status() == reqwest::StatusCode::NOT_FOUND {
        return Err(Error::NotFound("no such run".into()));
    }
    if !patch_resp.status().is_success() {
        let code = patch_resp.status().as_u16();
        let body = patch_resp.text().await.unwrap_or_default();
        return Err(Error::Internal(format!(
            "Airflow cancel error {code}: {body}"
        )));
    }

    let mut uow = Uow::begin(&app).await?;
    uow.audit(
        ctx.org(),
        &Who::of(&ctx.identity),
        "pipeline.cancel",
        &format!("pipeline {id} run {run}"),
        "ok",
    )
    .await?;
    uow.commit().await?;

    Ok(StatusCode::NO_CONTENT)
}

/// Retries a step in a run (clears the task instance and downstream). Needs EXECUTE.
#[utoipa::path(
    post, path = "/api/v1/workspaces/{ws}/pipelines/{id}/runs/{run}/steps/{step}/retry", operation_id = "pipelines_retry_step", tag = "pipelines",
    summary = "Retry a pipeline step",
    responses((status = 204, description = "Step retried"))
)]
async fn retry_step(State(app): State<Shared>, ctx: WsCtx) -> Result<StatusCode> {
    let id = ctx
        .params
        .get("id")
        .ok_or_else(|| Error::NotFound("not found".into()))?;
    let run = ctx
        .params
        .get("run")
        .ok_or_else(|| Error::NotFound("not found".into()))?;
    let step = ctx
        .params
        .get("step")
        .ok_or_else(|| Error::NotFound("not found".into()))?;

    let (_entry, _def) = service::get(&app, &ctx, id).await?;
    let (_, target) = catalogs::target_in(&app, &ctx.workspace.id, ctx.org(), id).await?;
    iam::require(
        &app,
        &ctx.identity,
        ctx.org(),
        &ctx.sides,
        Privilege::Execute,
        &target,
    )
    .await?;

    let airflow_url = app
        .airflow_url
        .as_deref()
        .ok_or_else(|| Error::Unavailable("pipelines are not set up on this server".into()))?;
    let base = airflow_url.trim_end_matches('/');
    let token = token::token_for(&app, &ctx).await?;
    let dag = dag_id(id);

    let clear_resp = http()
        .post(format!("{base}/api/v2/dags/{dag}/clearTaskInstances"))
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::ACCEPT, "application/json")
        .json(&json!({
            "dry_run": false,
            "dag_run_id": run,
            "task_ids": [step],
            "include_downstream": true,
            "reset_dag_runs": true,
            "only_failed": false
        }))
        .send()
        .await
        .map_err(|e| Error::Unavailable(format!("could not reach Airflow: {e}")))?;

    if clear_resp.status() == reqwest::StatusCode::NOT_FOUND {
        return Err(Error::NotFound("no such step or run".into()));
    }
    if !clear_resp.status().is_success() {
        let code = clear_resp.status().as_u16();
        let body = clear_resp.text().await.unwrap_or_default();
        return Err(Error::Internal(format!(
            "Airflow clear task error {code}: {body}"
        )));
    }

    let mut uow = Uow::begin(&app).await?;
    uow.audit(
        ctx.org(),
        &Who::of(&ctx.identity),
        "pipeline.retry",
        &format!("pipeline {id} run {run} step {step}"),
        "ok",
    )
    .await?;
    uow.commit().await?;

    Ok(StatusCode::NO_CONTENT)
}

/// Pauses a pipeline. Needs EXECUTE.
#[utoipa::path(
    put, path = "/api/v1/workspaces/{ws}/pipelines/{id}/pause", operation_id = "pipelines_pause_pipeline", tag = "pipelines",
    summary = "Pause a pipeline",
    responses((status = 204, description = "Pipeline paused"))
)]
async fn pause_pipeline(State(app): State<Shared>, ctx: WsCtx) -> Result<StatusCode> {
    let id = ctx
        .params
        .get("id")
        .ok_or_else(|| Error::NotFound("not found".into()))?;

    let (_entry, _def) = service::get(&app, &ctx, id).await?;
    let (_, target) = catalogs::target_in(&app, &ctx.workspace.id, ctx.org(), id).await?;
    iam::require(
        &app,
        &ctx.identity,
        ctx.org(),
        &ctx.sides,
        Privilege::Execute,
        &target,
    )
    .await?;

    let airflow_url = app
        .airflow_url
        .as_deref()
        .ok_or_else(|| Error::Unavailable("pipelines are not set up on this server".into()))?;
    let base = airflow_url.trim_end_matches('/');
    let token = token::token_for(&app, &ctx).await?;
    let dag = dag_id(id);

    let patch_resp = http()
        .patch(format!("{base}/api/v2/dags/{dag}"))
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::ACCEPT, "application/json")
        .json(&json!({ "is_paused": true }))
        .send()
        .await
        .map_err(|e| Error::Unavailable(format!("could not reach Airflow: {e}")))?;

    if patch_resp.status() == reqwest::StatusCode::NOT_FOUND {
        return Err(Error::NotFound("not found".into()));
    }
    if !patch_resp.status().is_success() {
        let code = patch_resp.status().as_u16();
        let body = patch_resp.text().await.unwrap_or_default();
        return Err(Error::Internal(format!(
            "Airflow pause error {code}: {body}"
        )));
    }

    let mut uow = Uow::begin(&app).await?;
    uow.audit(
        ctx.org(),
        &Who::of(&ctx.identity),
        "pipeline.pause",
        &format!("pipeline {id}"),
        "ok",
    )
    .await?;
    uow.commit().await?;

    Ok(StatusCode::NO_CONTENT)
}

/// Resumes a pipeline. Needs EXECUTE.
#[utoipa::path(
    put, path = "/api/v1/workspaces/{ws}/pipelines/{id}/resume", operation_id = "pipelines_resume_pipeline", tag = "pipelines",
    summary = "Resume a pipeline",
    responses((status = 204, description = "Pipeline resumed"))
)]
async fn resume_pipeline(State(app): State<Shared>, ctx: WsCtx) -> Result<StatusCode> {
    let id = ctx
        .params
        .get("id")
        .ok_or_else(|| Error::NotFound("not found".into()))?;

    let (_entry, _def) = service::get(&app, &ctx, id).await?;
    let (_, target) = catalogs::target_in(&app, &ctx.workspace.id, ctx.org(), id).await?;
    iam::require(
        &app,
        &ctx.identity,
        ctx.org(),
        &ctx.sides,
        Privilege::Execute,
        &target,
    )
    .await?;

    let airflow_url = app
        .airflow_url
        .as_deref()
        .ok_or_else(|| Error::Unavailable("pipelines are not set up on this server".into()))?;
    let base = airflow_url.trim_end_matches('/');
    let token = token::token_for(&app, &ctx).await?;
    let dag = dag_id(id);

    let patch_resp = http()
        .patch(format!("{base}/api/v2/dags/{dag}"))
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::ACCEPT, "application/json")
        .json(&json!({ "is_paused": false }))
        .send()
        .await
        .map_err(|e| Error::Unavailable(format!("could not reach Airflow: {e}")))?;

    if patch_resp.status() == reqwest::StatusCode::NOT_FOUND {
        return Err(Error::NotFound("not found".into()));
    }
    if !patch_resp.status().is_success() {
        let code = patch_resp.status().as_u16();
        let body = patch_resp.text().await.unwrap_or_default();
        return Err(Error::Internal(format!(
            "Airflow resume error {code}: {body}"
        )));
    }

    let mut uow = Uow::begin(&app).await?;
    uow.audit(
        ctx.org(),
        &Who::of(&ctx.identity),
        "pipeline.resume",
        &format!("pipeline {id}"),
        "ok",
    )
    .await?;
    uow.commit().await?;

    Ok(StatusCode::NO_CONTENT)
}

/// `starting` (Airflow has not read the pipeline yet), `paused` or `active`, as the list says it. When Airflow cannot be asked, `active`.
pub async fn state_of(app: &Shared, ctx: &WsCtx, id: &str) -> &'static str {
    let Some(airflow_url) = app.airflow_url.as_deref() else {
        return "active";
    };
    let Ok(token) = token::token_for(app, ctx).await else {
        return "active";
    };
    let base = airflow_url.trim_end_matches('/');
    let dag = dag_id(id);
    let resp = http()
        .get(format!("{base}/api/v2/dags/{dag}"))
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .header(header::ACCEPT, "application/json")
        .send()
        .await;
    match resp {
        Ok(r) if r.status().is_success() => {
            let paused = r
                .json::<Value>()
                .await
                .is_ok_and(|body| body["is_paused"].as_bool().unwrap_or(false));
            if paused { "paused" } else { "active" }
        }
        Ok(r)
            if matches!(
                r.status(),
                reqwest::StatusCode::NOT_FOUND | reqwest::StatusCode::FORBIDDEN
            ) =>
        {
            "starting"
        }
        _ => "active",
    }
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct BackfillRequest {
    from: String,
    to: String,
    #[serde(default)]
    reprocess: Option<String>,
    #[serde(default)]
    params: serde_json::Map<String, Value>,
    /// Only count the runs the range would make: nothing starts and nothing is audited.
    #[serde(default)]
    dry_run: bool,
}

/// The most runs one backfill may make.
const MAX_BACKFILL_RUNS: usize = 100;

async fn answer_of(
    reply: std::result::Result<reqwest::Response, reqwest::Error>,
) -> Result<(reqwest::StatusCode, Value)> {
    let reply = reply.map_err(|e| Error::Unavailable(format!("could not reach Airflow: {e}")))?;
    let status = reply.status();
    Ok((status, reply.json().await.unwrap_or(Value::Null)))
}

/// What Airflow's refusal of a backfill means to the caller.
fn refused_or_starting(status: reqwest::StatusCode, answer: &Value) -> Result<()> {
    if matches!(
        status,
        reqwest::StatusCode::NOT_FOUND | reqwest::StatusCode::FORBIDDEN
    ) {
        return Err(Error::Conflict(
            "the pipeline is starting: Airflow has not read it yet, try again in a few seconds"
                .into(),
        ));
    }
    if status == reqwest::StatusCode::CONFLICT
        || status == reqwest::StatusCode::UNPROCESSABLE_ENTITY
        || status == reqwest::StatusCode::BAD_REQUEST
    {
        let why = answer["detail"]
            .as_str()
            .unwrap_or("Airflow refused the range");
        return Err(Error::Invalid(format!("backfill: {why}")));
    }
    if !status.is_success() {
        tracing::warn!(status = status.as_u16(), "Airflow refused a backfill");
        return Err(Error::Unavailable(
            "Airflow could not start the backfill".into(),
        ));
    }
    Ok(())
}

/// Runs a scheduled pipeline for past periods, through Airflow's backfills. Needs EXECUTE.
#[utoipa::path(
    post, path = "/api/v1/workspaces/{ws}/pipelines/{id}/backfills", operation_id = "pipelines_backfill_pipeline", tag = "pipelines", request_body = BackfillRequest,
    summary = "Run a scheduled pipeline for past periods",
    description = "Needs EXECUTE. One run for each period the schedule would have run between `from` and `to` (at most 100 runs); the runs show with trigger `backfill`. A pipeline with no schedule has no periods: 409.",
    responses((status = 200, description = "With dry_run: {runs}", body = Backfill), (status = 202, description = "The backfill is started: {id, runs}", body = Backfill), (status = 400, description = "The range or a parameter is not valid", body = Problem, content_type = "application/problem+json"), (status = 404, description = "No such pipeline", body = Problem, content_type = "application/problem+json"), (status = 409, description = "The pipeline has no schedule", body = Problem, content_type = "application/problem+json"))
)]
async fn backfill_pipeline(
    State(app): State<Shared>,
    ctx: WsCtx,
    body: Bytes,
) -> Result<(StatusCode, Json<Backfill>)> {
    let id = ctx
        .params
        .get("id")
        .ok_or_else(|| Error::NotFound("not found".into()))?;
    let request: BackfillRequest = body_json(&body)?;
    let (_entry, def) = service::get(&app, &ctx, id).await?;
    let (_, target) = catalogs::target_in(&app, &ctx.workspace.id, ctx.org(), id).await?;
    iam::require(
        &app,
        &ctx.identity,
        ctx.org(),
        &ctx.sides,
        Privilege::Execute,
        &target,
    )
    .await?;
    if def.schedule.is_none() {
        return Err(Error::Conflict(
            "the pipeline has no schedule, so it has no past periods to run".into(),
        ));
    }
    let values = resolve_params(&def, &request.params).map_err(Error::Invalid)?;
    let reprocess = match request.reprocess.as_deref().unwrap_or("none") {
        "none" => "none",
        "failed" => "failed",
        "completed" => "completed",
        _ => {
            return Err(Error::Invalid(
                "reprocess is none, failed or completed".into(),
            ));
        }
    };
    let (from, to) = (parse_ms(Some(&request.from)), parse_ms(Some(&request.to)));
    let (Some(from_ms), Some(to_ms)) = (from, to) else {
        return Err(Error::Invalid(
            "from and to are dates with a time, like 2026-11-01T00:00:00Z".into(),
        ));
    };
    if from_ms >= to_ms || to_ms > crate::kernel::now_ms() {
        return Err(Error::Invalid(
            "from is before to, and to is not in the future".into(),
        ));
    }
    let airflow_url = app
        .airflow_url
        .as_deref()
        .ok_or_else(|| Error::Unavailable("pipelines are not set up on this server".into()))?;
    let base = airflow_url.trim_end_matches('/');
    let token = token::token_for(&app, &ctx).await?;
    let body = json!({
        "dag_id": dag_id(id),
        "from_date": request.from,
        "to_date": request.to,
        "reprocess_behavior": reprocess,
        "max_active_runs": def.max_active_runs.unwrap_or(1),
        "run_backwards": false,
        "dag_run_conf": { "params": values },
    });
    let ask = |path: &'static str| {
        http()
            .post(format!("{base}/api/v2/backfills{path}"))
            .header(header::AUTHORIZATION, format!("Bearer {token}"))
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::ACCEPT, "application/json")
            .json(&body)
            .send()
    };
    // First only count: the periods the schedule has in the range, so too many are refused before anything is made.
    let (status, answer) = answer_of(ask("/dry_run").await).await?;
    refused_or_starting(status, &answer)?;
    let periods = answer["backfills"].as_array().map_or(0, Vec::len);
    if periods == 0 {
        return Err(Error::Invalid(
            "the schedule has no period in that range".into(),
        ));
    }
    if periods > MAX_BACKFILL_RUNS {
        return Err(Error::Invalid(format!(
            "that range has {periods} runs; a backfill makes at most {MAX_BACKFILL_RUNS}"
        )));
    }
    if request.dry_run {
        return Ok((
            StatusCode::OK,
            Json(Backfill {
                id: None,
                runs: periods,
            }),
        ));
    }
    let (status, answer) = answer_of(ask("").await).await?;
    refused_or_starting(status, &answer)?;
    let mut uow = Uow::begin(&app).await?;
    uow.audit(
        ctx.org(),
        &Who::of(&ctx.identity),
        "pipeline.backfill",
        &format!("pipeline {id}"),
        "ok",
    )
    .await?;
    uow.commit().await?;
    Ok((
        StatusCode::ACCEPTED,
        Json(Backfill {
            id: Some(answer["id"].clone()),
            runs: periods,
        }),
    ))
}

#[must_use]
pub fn routes() -> Routes {
    Routes::new()
        .get("/api/v1/workspaces/{ws}/pipelines", list_pipelines)
        .get(
            "/api/v1/workspaces/{ws}/pipelines/{id}/runs",
            list_pipeline_runs,
        )
        .post(
            "/api/v1/workspaces/{ws}/pipelines/{id}/runs",
            trigger_pipeline,
        )
        .post(
            "/api/v1/workspaces/{ws}/pipelines/{id}/backfills",
            backfill_pipeline,
        )
        .post(
            "/api/v1/workspaces/{ws}/pipelines/{id}/runs/{run}/cancel",
            cancel_pipeline_run,
        )
        .post(
            "/api/v1/workspaces/{ws}/pipelines/{id}/runs/{run}/steps/{step}/retry",
            retry_step,
        )
        .put(
            "/api/v1/workspaces/{ws}/pipelines/{id}/pause",
            pause_pipeline,
        )
        .put(
            "/api/v1/workspaces/{ws}/pipelines/{id}/resume",
            resume_pipeline,
        )
}

/// This area's part of the `OpenAPI` document.
#[derive(OpenApi)]
#[openapi(
    paths(
        list_pipelines,
        list_pipeline_runs,
        trigger_pipeline,
        backfill_pipeline,
        cancel_pipeline_run,
        retry_step,
        pause_pipeline,
        resume_pipeline
    ),
    components(schemas(Problem))
)]
pub struct Doc;
