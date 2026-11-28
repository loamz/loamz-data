//! Overview service and routes for pipelines (proposal 0014 addendum):
//! list pipelines with summary status, list runs with step instances and loamz run ids,
//! trigger, cancel, retry steps, pause, and resume.
//!
//! Calls Airflow at `app.airflow_url` with the caller's short token minted via `door::token_for`.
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
    extract::{Query, State},
    http::{StatusCode, header},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::Row;

use super::{door, model::dag_id, service};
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
        http::Routes,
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
    if run_type == Some("scheduled") || triggered_by == Some("timetable") {
        "schedule"
    } else if triggered_by == Some("rest_api") {
        "api"
    } else {
        "manual"
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct LastRunSummary {
    pub id: String,
    pub state: String,
    pub started_ms: Option<i64>,
    pub duration_ms: Option<i64>,
}

#[derive(Clone, Debug, Serialize)]
pub struct PipelineSummaryItem {
    pub id: String,
    pub name: String,
    pub path: String,
    pub description: String,
    pub owner: String,
    pub schedule: Option<String>,
    pub paused: bool,
    pub steps: usize,
    pub last_run: Option<LastRunSummary>,
    pub next_run_ms: Option<i64>,
}

#[derive(Deserialize)]
pub struct ListPipelinesParams {
    pub q: Option<String>,
    pub state: Option<String>,
    pub limit: Option<usize>,
}

/// Lists pipelines in a workspace that the caller has SELECT on, with their summary and Airflow run status.
async fn list_pipelines(
    State(app): State<Shared>,
    ctx: WsCtx,
    Query(params): Query<ListPipelinesParams>,
) -> Result<Json<Value>> {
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

    if let Some(airflow_url) = app.airflow_url.as_deref() {
        let base = airflow_url.trim_end_matches('/');
        if let Ok(token) = door::token_for(&app, &ctx).await {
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
                    "{base}/api/v2/dags/~/dagRuns?order_by=-id&limit=100"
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

    let mut items = Vec::new();
    for (id, name, path, desc, owner, schedule, steps) in visible {
        let dag = dag_id(&id);
        let (paused, next_run_ms) = airflow_dags.get(&dag).copied().unwrap_or((false, None));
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
            if st_lower == "paused" {
                if !paused {
                    continue;
                }
            } else if st_lower == "active" {
                if paused {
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

        items.push(PipelineSummaryItem {
            id,
            name,
            path,
            description: desc,
            owner,
            schedule,
            paused,
            steps,
            last_run,
            next_run_ms,
        });
    }

    if let Some(limit) = params.limit {
        items.truncate(limit);
    }

    Ok(Json(json!({ "items": items })))
}

#[derive(Clone, Debug, Serialize)]
pub struct StepRunItem {
    pub id: String,
    pub state: String,
    pub loamz_run_id: Option<String>,
    pub tries: u64,
    pub started_ms: Option<i64>,
    pub finished_ms: Option<i64>,
}

#[derive(Clone, Debug, Serialize)]
pub struct PipelineRunItem {
    pub id: String,
    pub state: String,
    pub trigger: String,
    pub started_ms: Option<i64>,
    pub finished_ms: Option<i64>,
    pub duration_ms: Option<i64>,
    pub steps: Vec<StepRunItem>,
}

#[derive(Deserialize)]
pub struct ListRunsParams {
    pub limit: Option<usize>,
    pub before_ms: Option<i64>,
}

/// Lists runs of a pipeline with their steps and linked Loamz run ids. Needs SELECT.
async fn list_pipeline_runs(
    State(app): State<Shared>,
    ctx: WsCtx,
    Query(params): Query<ListRunsParams>,
) -> Result<Json<Value>> {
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
    let token = door::token_for(&app, &ctx).await?;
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

    if resp.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(Json(json!({ "items": [] })));
    }
    if !resp.status().is_success() {
        return Err(Error::Internal(
            "Airflow returned an error reading dag runs".into(),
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
            steps,
        });
    }

    Ok(Json(json!({ "items": items })))
}

/// Triggers a pipeline run. Needs EXECUTE. Unpauses nothing; returns 409 if paused.
async fn trigger_pipeline(
    State(app): State<Shared>,
    ctx: WsCtx,
) -> Result<(StatusCode, Json<Value>)> {
    let id = ctx
        .params
        .get("id")
        .ok_or_else(|| Error::NotFound("not found".into()))?;

    Ok((StatusCode::ACCEPTED, Json(run(&app, &ctx, id).await?)))
}

/// Shared pipeline trigger for workspace API clients. Requires SELECT and EXECUTE.
pub async fn run(app: &Shared, ctx: &WsCtx, id: &str) -> Result<Value> {
    // Requires SELECT (404 if not visible) then EXECUTE
    let (_entry, _def) = service::get(app, ctx, id).await?;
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
    let token = door::token_for(app, ctx).await?;
    let dag = dag_id(id);

    // Check if paused
    let dag_resp = http()
        .get(format!("{base}/api/v2/dags/{dag}"))
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .header(header::ACCEPT, "application/json")
        .send()
        .await
        .map_err(|e| Error::Unavailable(format!("could not reach Airflow: {e}")))?;

    if dag_resp.status() == reqwest::StatusCode::NOT_FOUND {
        return Err(Error::NotFound("not found".into()));
    }
    if !dag_resp.status().is_success() {
        return Err(Error::Internal(
            "Airflow returned an error reading dag".into(),
        ));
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
        .json(&json!({ "logical_date": null }))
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

    Ok(json!({ "id": run_id }))
}

/// Cancels a running pipeline run. Needs EXECUTE.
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
    let token = door::token_for(&app, &ctx).await?;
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
    let token = door::token_for(&app, &ctx).await?;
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
    let token = door::token_for(&app, &ctx).await?;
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
    let token = door::token_for(&app, &ctx).await?;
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

/// Helper for `pipelines::api::get` to fetch the paused state of a pipeline from Airflow.
pub async fn is_paused(app: &Shared, ctx: &WsCtx, id: &str) -> Result<bool> {
    let Some(airflow_url) = app.airflow_url.as_deref() else {
        return Ok(false);
    };
    let Ok(token) = door::token_for(app, ctx).await else {
        return Ok(false);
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
            let body: Value = r.json().await.map_err(|e| Error::Internal(e.to_string()))?;
            Ok(body["is_paused"].as_bool().unwrap_or(false))
        }
        _ => Ok(false),
    }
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
