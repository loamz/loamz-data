use std::time::Duration;

use axum::{
    Json,
    body::Bytes,
    extract::{FromRequestParts, Path, Query, State},
    http::{StatusCode, header::AUTHORIZATION, request::Parts},
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use utoipa::{OpenApi, ToSchema};

use super::{
    model::{IDLE_STOP_MS, Run, RunFilter, Target as TargetRow, is_terminal},
    service::{self, Ctx, ImportRequest, JobRequest, Report, SqlRequest},
};
use crate::{
    governance::context::WsCtx,
    kernel::{
        error::{Error, Result},
        http::{Routes, json as body_json},
        now_ms,
        openapi::Problem,
        state::Shared,
    },
};

pub(crate) fn ctx(c: &WsCtx) -> Ctx<'_> {
    Ctx {
        identity: &c.identity,
        workspace: &c.workspace,
        standing: c.standing,
        sides: &c.sides,

        pipeline_run: None,
        function_call: None,
    }
}

fn param(params: &std::collections::HashMap<String, String>, name: &str) -> Result<String> {
    params
        .get(name)
        .cloned()
        .ok_or_else(|| Error::Internal(format!("the route has no {name}")))
}

fn json_of(text: &str) -> Value {
    serde_json::from_str(text).unwrap_or(Value::Null)
}

#[derive(Serialize, ToSchema)]
pub(crate) struct RunView {
    id: String,
    kind: String,
    state: String,
    title: String,
    requested_by: String,
    on_behalf_of: String,
    target_id: String,
    created_ms: i64,
    started_ms: i64,
    finished_ms: i64,
    error: String,
    exit_code: i64,
    cancelling: bool,
    queued_ms: i64,
    run_ms: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    spec: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    stdout: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    stderr: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    result_access: Option<&'static str>,
}

#[derive(Serialize, ToSchema)]
struct Runs {
    items: Vec<RunView>,
}

/// A run as people see it. A list leaves out what can be large. Who it runs as is never shown.
pub(crate) fn run_view(r: &Run, detail: bool) -> RunView {
    let spec = detail.then(|| {
        let mut spec = json_of(&r.spec);
        if let Some(o) = spec.as_object_mut() {
            o.remove("as");
            // A download address may carry a signature.
            if o.contains_key("fetch") {
                o.insert("fetch".into(), Value::Bool(true));
            }
        }
        spec
    });
    RunView {
        id: r.id.clone(),
        kind: r.kind.clone(),
        state: r.state.clone(),
        title: r.title.clone(),
        requested_by: r.requested_by.clone(),
        on_behalf_of: r.on_behalf_of.clone(),
        target_id: r.target_id.clone(),
        created_ms: r.created_ms,
        started_ms: r.started_ms,
        finished_ms: r.finished_ms,
        error: if detail {
            r.error.clone()
        } else {
            String::new()
        },
        exit_code: r.exit_code,
        cancelling: r.cancel && !is_terminal(&r.state),
        queued_ms: waited(r, true),
        run_ms: waited(r, false),
        spec,
        stdout: detail.then(|| r.stdout.clone()),
        stderr: detail.then(|| r.stderr.clone()),
        result: detail.then(|| json_of(&r.result)),
        result_access: detail.then_some("available"),
    }
}

/// A history record survives loss of input access and omits results and process output.
/// Only a direct submitter may see the full text of their SQL statement.
fn restricted_view(r: &Run, c: &WsCtx) -> RunView {
    let mut view = run_view(r, false);
    view.result_access = Some("restricted");
    let direct_owner = c.identity.actor.is_none()
        && r.on_behalf_of.is_empty()
        && r.requested_by == c.identity.subject;
    if direct_owner && r.kind == "sql" {
        if let Some(sql) = json_of(&r.spec)["sql"].as_str() {
            view.spec = Some(json!({"sql": sql}));
        }
    } else {
        view.title = if r.kind == "sql" { "Query" } else { "Job" }.into();
    }
    view
}

/// How long a run waited before it started (`queued`), or how long it ran (once it has ended); `-1` while that is not known yet. These
/// are differences of wall-clock times, and a clock that is stepped back (WSL2 does) must not make one negative.
fn waited(r: &Run, queued: bool) -> i64 {
    if queued {
        if r.started_ms > 0 {
            (r.started_ms - r.created_ms).max(0)
        } else {
            -1
        }
    } else if r.started_ms > 0 && r.finished_ms > 0 {
        (r.finished_ms - r.started_ms).max(0)
    } else {
        -1
    }
}

#[derive(Serialize, ToSchema)]
struct ComputeTarget {
    starting: bool,
    id: String,
    name: String,
    kind: String,
    online: bool,
    max_memory_mb: i64,
    max_cpu_millis: i64,
    last_seen_ms: i64,
    last_used_ms: i64,
    stopped_ms: i64,
    created_ms: i64,
    /// Returned only when a new machine secret is issued.
    #[serde(skip_serializing_if = "Option::is_none")]
    secret: Option<String>,
}

#[derive(Serialize, ToSchema)]
struct ComputeTargets {
    items: Vec<ComputeTarget>,
}

#[derive(Serialize, ToSchema)]
struct ComputeProviders {
    items: Vec<service::Provider>,
}

#[derive(Serialize, ToSchema)]
struct ResultLink {
    url: String,
    bytes: i64,
    format: &'static str,
    expires_ms: i64,
}

fn target_view(t: &TargetRow, now: i64, last_run_ms: i64, unfinished_since: i64) -> ComputeTarget {
    // A serverless target's `last_seen_ms` is when it was last started (positive) or stopped (negative) by hand; it is in use from
    // then or from its last run, whichever is later.
    let (started, stopped) = if t.serverless() {
        (t.last_seen_ms.max(0), (-t.last_seen_ms).max(0))
    } else {
        (0, 0)
    };
    // Serverless compute is starting when something is waiting on it and it had been idle (stopped or past its idle minute) when
    // that was asked for: the first statement after a stop pays for the start.
    let last_used = last_run_ms.max(started);
    let was_cold = unfinished_since > 0
        && (last_used == 0 || unfinished_since - last_used > IDLE_STOP_MS || stopped >= last_used);
    ComputeTarget {
        starting: t.serverless() && was_cold,
        id: t.id.clone(),
        name: t.name.clone(),
        kind: t.kind.clone(),
        online: t.online(now),
        max_memory_mb: t.max_memory_mb,
        max_cpu_millis: t.max_cpu_millis,
        last_seen_ms: t.last_seen_ms.max(0),
        last_used_ms: last_used,
        stopped_ms: stopped,
        created_ms: t.created_ms,
        secret: None,
    }
}

async fn listed(
    app: &Shared,
    identity: &crate::kernel::auth::Identity,
    workspace: &str,
) -> Result<Vec<ComputeTarget>> {
    let now = now_ms();
    let used = service::last_used(app, workspace).await?;
    let waiting = service::unfinished_since(app, workspace).await?;
    Ok(service::targets(app, identity, workspace)
        .await?
        .iter()
        .map(|t| {
            target_view(
                t,
                now,
                used.get(&t.id).copied().unwrap_or(0),
                waiting.get(&t.id).copied().unwrap_or(0),
            )
        })
        .collect())
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/compute/providers", operation_id = "compute_providers", tag = "compute", params(("ws" = String, Path)),
    summary = "The kinds of compute this server can create (a serverless SQL warehouse, a machine of your own) and whether each is available.",
    responses((status = 200, description = "OK", body = ComputeProviders), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"))
)]
async fn providers(State(app): State<Shared>, _c: WsCtx) -> Json<ComputeProviders> {
    Json(ComputeProviders {
        items: service::providers(&app),
    })
}

// ---- people ------------------------------------------------------------------------------------------------------

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/compute/targets", operation_id = "compute_list_targets", tag = "compute", params(("ws" = String, Path, description = "A workspace id.")),
    summary = "The compute attached to this workspace, and whether each is answering.",
    responses((status = 200, description = "The targets", body = ComputeTargets), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"))
)]
async fn list_targets(State(app): State<Shared>, c: WsCtx) -> Result<Json<ComputeTargets>> {
    Ok(Json(ComputeTargets {
        items: listed(&app, &c.identity, &c.workspace.id).await?,
    }))
}

/// The workspace's own cap on active runs (null: none).
#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/quota", operation_id = "compute_get_quota", tag = "compute", params(("ws" = String, Path, description = "A workspace id.")),
    summary = "The workspace's own cap on queued and running runs (null means none besides the organization's).",
    responses((status = 200, description = "The cap", body = Quota), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"))
)]
async fn get_quota(State(app): State<Shared>, c: WsCtx) -> Result<Json<Quota>> {
    Ok(Json(Quota {
        max_active_runs: service::quota(&app, &ctx(&c)).await?,
    }))
}

#[derive(Deserialize, Serialize, ToSchema)]
struct Quota {
    max_active_runs: Option<i64>,
}

#[utoipa::path(
    put, path = "/api/v1/workspaces/{ws}/quota", operation_id = "compute_set_quota", tag = "compute", params(("ws" = String, Path, description = "A workspace id.")), request_body = Quota,
    summary = "Set the workspace's cap on queued and running runs, or null to remove it. Account admins.",
    responses((status = 204, description = "Set"), (status = 400, description = "The request is not valid.", body = Problem, content_type = "application/problem+json"), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 403, description = "The caller lacks permission.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"))
)]
async fn set_quota(State(app): State<Shared>, c: WsCtx, body: Bytes) -> Result<StatusCode> {
    let req: Quota = body_json(&body)?;
    service::set_quota(&app, &ctx(&c), req.max_active_runs).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Which compute may read a catalog (an empty list: any compute of the workspace).
#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/catalogs/{catalog}/compute", operation_id = "compute_catalog_policy", tag = "compute", params(("ws" = String, Path, description = "A workspace id."), ("catalog" = String, Path)),
    summary = "Which of the workspace's compute may read this catalog. An empty list means any of it.",
    responses((status = 200, description = "The compute ids", body = CatalogPolicy), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"))
)]
async fn catalog_policy(State(app): State<Shared>, c: WsCtx) -> Result<Json<CatalogPolicy>> {
    let ids = service::catalog_policy(&app, &ctx(&c), &param(&c.params, "catalog")?).await?;
    Ok(Json(CatalogPolicy { compute: ids }))
}

#[derive(Deserialize, Serialize, ToSchema)]
struct CatalogPolicy {
    compute: Vec<String>,
}

#[utoipa::path(
    put, path = "/api/v1/workspaces/{ws}/catalogs/{catalog}/compute", operation_id = "compute_set_catalog_policy", tag = "compute", params(("ws" = String, Path, description = "A workspace id."), ("catalog" = String, Path)), request_body = CatalogPolicy,
    summary = "Say which of the workspace's compute may read this catalog (an empty list means any). Needs MANAGE on the catalog.",
    responses((status = 204, description = "Set"), (status = 400, description = "The request is not valid.", body = Problem, content_type = "application/problem+json"), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 403, description = "The caller lacks permission.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"))
)]
async fn set_catalog_policy(
    State(app): State<Shared>,
    c: WsCtx,
    body: Bytes,
) -> Result<StatusCode> {
    let req: CatalogPolicy = body_json(&body)?;
    service::set_catalog_policy(&app, &ctx(&c), &param(&c.params, "catalog")?, &req.compute)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, ToSchema)]
struct Statement {
    sql: String,
    limit: Option<i64>,
    target: Option<String>,
    /// Keep the whole result as an Arrow file, read from `/runs/{id}/result`.
    #[serde(default)]
    export: bool,
    /// Keep the whole result as a Parquet file in one of the person's volumes.
    save: Option<service::SaveTo>,
    idempotency_key: Option<String>,
    /// How long to wait for the answer, in seconds, before getting the run back to ask about later.
    wait_s: Option<u64>,
}

/// Runs a statement and waits a while for its rows. It comes back finished (200), or still running (202) with the id to ask about.
#[utoipa::path(
    post, path = "/api/v1/workspaces/{ws}/sql/statements", operation_id = "compute_statement", tag = "compute", params(("ws" = String, Path, description = "A workspace id.")), request_body = Statement,
    summary = "Run a SQL statement and wait a while for its rows.",
    description = "Needs the `sql-access` entitlement and `SELECT` on every table it reads. The statement is parsed first: only one plain query is accepted, and every table must be named `catalog.schema.table`. It comes back finished (200) or still running (202), with the run's id to ask about. When input access cannot be verified the response has result_access=restricted and omits rows and output.",
    responses((status = 200, description = "The finished run, with its rows", body = RunView), (status = 202, description = "Still running", body = RunView), (status = 400, description = "The request is not valid.", body = Problem, content_type = "application/problem+json"), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 403, description = "The caller lacks permission.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"), (status = 409, description = "The change conflicts with current state.", body = Problem, content_type = "application/problem+json"), (status = 429, description = "The request did not complete.", body = Problem, content_type = "application/problem+json"))
)]
async fn statement(State(app): State<Shared>, c: WsCtx, body: Bytes) -> Result<Response> {
    let req: Statement = body_json(&body)?;
    let k = ctx(&c);
    let run = service::submit_sql(
        &app,
        &k,
        SqlRequest {
            sql: req.sql,
            limit: req.limit,
            target: req.target,
            export: req.export,
            save: req.save,
            idempotency_key: req.idempotency_key,
        },
    )
    .await?;
    let run = service::wait(
        &app,
        &k,
        run,
        Duration::from_secs(req.wait_s.unwrap_or(30).min(60)),
    )
    .await?;
    let code = if is_terminal(&run.state) {
        StatusCode::OK
    } else {
        StatusCode::ACCEPTED
    };
    let view = if service::require_detail(&app, &k, &run).await.is_ok() {
        run_view(&run, true)
    } else {
        restricted_view(&run, &c)
    };
    Ok((code, Json(view)).into_response())
}

#[utoipa::path(
    post, path = "/api/v1/workspaces/{ws}/imports", operation_id = "compute_submit_import", tag = "compute", params(("ws" = String, Path, description = "A workspace id.")), request_body = service::ImportRequest,
    summary = "Bring a file in as a table. A job the server writes runs on the workspace's compute, reads the file (from a volume, or downloaded by the machine from an https address) and writes the table through the catalog. Needs READ on the volume and CREATE TABLE on the schema (MODIFY to append or replace). Answers 202 with the run.",
    responses((status = 202, description = "The run that does the import", body = RunView), (status = 400, description = "The request is not valid.", body = Problem, content_type = "application/problem+json"), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 403, description = "The caller lacks permission.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"), (status = 409, description = "The change conflicts with current state.", body = Problem, content_type = "application/problem+json"))
)]
async fn submit_import(
    State(app): State<Shared>,
    c: WsCtx,
    body: Bytes,
) -> Result<(StatusCode, Json<RunView>)> {
    let req: ImportRequest = body_json(&body)?;
    let run = service::submit_import(&app, &ctx(&c), req).await?;
    Ok((StatusCode::ACCEPTED, Json(run_view(&run, false))))
}

#[derive(Deserialize, ToSchema)]
struct MaintenanceBody {
    action: String,
    older_than: Option<i64>,
}

#[utoipa::path(
    post, path = "/api/v1/workspaces/{ws}/tables/{id}/maintenance", operation_id = "compute_submit_maintenance", tag = "compute", params(("ws" = String, Path), ("id" = String, Path)), request_body = MaintenanceBody,
    summary = "Queue table compaction or snapshot expiry. Needs MODIFY and no applicable row or column rules.",
    responses((status = 202, description = "The queued maintenance run.", body = RunView), (status = 400, description = "The request is not valid.", body = Problem, content_type = "application/problem+json"), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"), (status = 403, description = "The caller lacks permission.", body = Problem, content_type = "application/problem+json"))
)]
async fn submit_maintenance(
    State(app): State<Shared>,
    c: WsCtx,
    body: Bytes,
) -> Result<(StatusCode, Json<RunView>)> {
    let req: MaintenanceBody = body_json(&body)?;
    let run = service::submit_maintenance(
        &app,
        &ctx(&c),
        &param(&c.params, "id")?,
        &req.action,
        req.older_than,
    )
    .await?;
    Ok((StatusCode::ACCEPTED, Json(run_view(&run, false))))
}

#[utoipa::path(
    post, path = "/api/v1/workspaces/{ws}/runs", operation_id = "compute_submit_job", tag = "compute", params(("ws" = String, Path, description = "A workspace id.")), request_body = service::JobRequest,
    summary = "Run a job: a Python script with read-only inputs and one output volume.",
    description = "Needs the `compute-create` entitlement, `SELECT` or `READ VOLUME` on each input and `WRITE VOLUME` on the output.",
    responses((status = 202, description = "Queued", body = RunView), (status = 400, description = "The request is not valid.", body = Problem, content_type = "application/problem+json"), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 403, description = "The caller lacks permission.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"), (status = 409, description = "The change conflicts with current state.", body = Problem, content_type = "application/problem+json"), (status = 429, description = "The request did not complete.", body = Problem, content_type = "application/problem+json"))
)]
async fn submit_job(
    State(app): State<Shared>,
    c: WsCtx,
    body: Bytes,
) -> Result<(StatusCode, Json<RunView>)> {
    let req: JobRequest = body_json(&body)?;
    let run = service::submit_job(&app, &ctx(&c), req).await?;
    Ok((StatusCode::ACCEPTED, Json(run_view(&run, false))))
}

#[derive(Deserialize)]
struct ListParams {
    kind: Option<String>,
    limit: Option<i64>,
    /// Only what this person asked for (an admin's narrowing; everyone else sees only their own anyway).
    by: Option<String>,
    target: Option<String>,
    state: Option<String>,
    since_ms: Option<i64>,
    /// The page cursor: the `created_ms` of the oldest run of the page before.
    before_ms: Option<i64>,
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/runs", operation_id = "compute_list_runs", tag = "compute", params(("ws" = String, Path, description = "A workspace id."), ("kind" = Option<String>, Query), ("by" = Option<String>, Query, description = "Only what this person asked for (a workspace admin's narrowing; everyone else is shown their own)."), ("target" = Option<String>, Query, description = "Only runs on this compute."), ("state" = Option<String>, Query, description = "queued, running, succeeded, failed, cancelled or timed_out."), ("since_ms" = Option<i64>, Query, description = "Only runs asked for at or after this time."), ("before_ms" = Option<i64>, Query, description = "The page cursor: the created_ms of the oldest run of the page before."), ("limit" = Option<i64>, Query)),
    summary = "The workspace's runs, newest first: your own, or everyone's for a workspace admin.",
    responses((status = 200, description = "The runs, without their rows or output", body = Runs), (status = 400, description = "The request is not valid.", body = Problem, content_type = "application/problem+json"), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"))
)]
async fn list_runs(
    State(app): State<Shared>,
    c: WsCtx,
    Query(p): Query<ListParams>,
) -> Result<Json<Runs>> {
    if p.kind.as_deref().is_some_and(|k| k != "sql" && k != "job") {
        return Err(Error::Invalid("kind must be sql or job".into()));
    }
    if p.state
        .as_deref()
        .is_some_and(|s| !crate::compute::model::STATES.contains(&s))
    {
        return Err(Error::Invalid("unknown state".into()));
    }
    let filter = RunFilter {
        by: p.by,
        kind: p.kind,
        target: p.target,
        state: p.state,
        since_ms: p.since_ms,
        before_ms: p.before_ms,
    };
    let runs = service::list(&app, &ctx(&c), filter, p.limit.unwrap_or(50)).await?;
    Ok(Json(Runs {
        items: runs.iter().map(|r| run_view(r, false)).collect(),
    }))
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/runs/{id}", operation_id = "compute_get_run", tag = "compute", params(("ws" = String, Path, description = "A workspace id."), ("id" = String, Path)),
    summary = "One run, with its history and, when authorized, its rows and output.",
    description = "When input access cannot be verified, result_access is restricted and results, logs, errors and input metadata are omitted. A directly submitted SQL statement remains visible to its submitter. Full details use result_access=available.",
    responses((status = 200, description = "The run with result_access indicating whether output is available.", body = RunView), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"))
)]
async fn get_run(State(app): State<Shared>, c: WsCtx) -> Result<Json<RunView>> {
    let context = ctx(&c);
    let run = service::get(&app, &context, &param(&c.params, "id")?).await?;
    let view = if service::require_detail(&app, &context, &run).await.is_ok() {
        run_view(&run, true)
    } else {
        restricted_view(&run, &c)
    };
    Ok(Json(view))
}

/// A statement's whole result: an Arrow IPC stream kept in the storage beside the data. The answer is a short-lived signed address;
/// the reader fetches it without any credential of ours (the bytes go from the bucket to the reader, not through this server).
#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/runs/{id}/result", operation_id = "compute_get_result", tag = "compute", params(("ws" = String, Path, description = "A workspace id."), ("id" = String, Path)),
    summary = "Get a short-lived address for a run's complete Arrow result.",
    description = "Requires current run-detail access. The address expires after a short time and is not included in run views.",
    responses((status = 200, description = "The signed address, byte count, format, and expiry time.", body = ResultLink), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"))
)]
async fn get_result(State(app): State<Shared>, c: WsCtx) -> Result<Json<ResultLink>> {
    let (url, bytes) = service::result_link(&app, &ctx(&c), &param(&c.params, "id")?).await?;
    Ok(Json(ResultLink {
        url,
        bytes,
        format: "application/vnd.apache.arrow.stream",
        expires_ms: now_ms() + service::RESULT_LINK_MS,
    }))
}

/// Deletes a thread's files in a volume (`threads/<thread>/`): the thread is closed to new work, its running job is cancelled, then its
/// files are deleted.
#[utoipa::path(
    delete, path = "/api/v1/workspaces/{ws}/volumes/{id}/threads/{thread}", operation_id = "compute_delete_thread", tag = "compute", params(("ws" = String, Path, description = "A workspace id."), ("id" = String, Path), ("thread" = String, Path)),
    summary = "Delete a thread's files in a volume (`threads/<thread>/`).",
    description = "Needs WRITE on the volume. In this order: the thread is closed to new saved results and committed outputs, the job that holds it is cancelled, and its files are deleted. It stays closed for ten minutes (409 for new work) and its files are deleted once more then, so nothing a late machine wrote remains.",
    responses((status = 204, description = "Deleted"), (status = 400, description = "The request is not valid.", body = Problem, content_type = "application/problem+json"), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"))
)]
async fn delete_thread(State(app): State<Shared>, c: WsCtx) -> Result<StatusCode> {
    service::delete_thread(
        &app,
        &ctx(&c),
        &param(&c.params, "id")?,
        &param(&c.params, "thread")?,
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    post, path = "/api/v1/workspaces/{ws}/runs/{id}/cancel", operation_id = "compute_cancel_run", tag = "compute", params(("ws" = String, Path, description = "A workspace id."), ("id" = String, Path)),
    summary = "Stop a run: at once if it has not started, otherwise when its compute next checks in.",
    responses((status = 202, description = "Stopping", body = RunView), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"), (status = 409, description = "The change conflicts with current state.", body = Problem, content_type = "application/problem+json"))
)]
async fn cancel_run(State(app): State<Shared>, c: WsCtx) -> Result<(StatusCode, Json<RunView>)> {
    let run = service::cancel(&app, &ctx(&c), &param(&c.params, "id")?).await?;
    Ok((StatusCode::ACCEPTED, Json(run_view(&run, false))))
}

// ---- the workspace admins' ---------------------------------------------------------------------------------------

#[derive(Deserialize, ToSchema)]
struct Target {
    name: String,
    /// `agent` (default) or `serverless`.
    kind: Option<String>,
    /// For serverless: the https address of the provider's endpoint.
    endpoint: Option<String>,
    max_memory_mb: Option<i64>,
    max_cpu_millis: Option<i64>,
}

/// The secret is in this answer and nowhere else, ever again.
#[utoipa::path(
    post, path = "/api/v1/workspaces/{ws}/compute/targets", operation_id = "compute_attach", tag = "compute", params(("ws" = String, Path, description = "A workspace id.")), request_body = Target,
    summary = "Attach compute to this workspace. Workspace admins.",
    description = "The answer carries the agent's secret, once. Only a hash of it is kept.",
    responses((status = 201, description = "Attached, with its secret", body = ComputeTarget), (status = 400, description = "The request is not valid.", body = Problem, content_type = "application/problem+json"), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 403, description = "The caller lacks permission.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"), (status = 409, description = "The change conflicts with current state.", body = Problem, content_type = "application/problem+json"))
)]
async fn attach(
    State(app): State<Shared>,
    c: WsCtx,
    body: Bytes,
) -> Result<(StatusCode, Json<ComputeTarget>)> {
    let req: Target = body_json(&body)?;
    if req.kind.as_deref() == Some(super::model::SERVERLESS) {
        let t = service::add_serverless(
            &app,
            &c.identity,
            &c.workspace.id,
            &req.name,
            req.endpoint.as_deref(),
            req.max_memory_mb.unwrap_or(2048),
            req.max_cpu_millis.unwrap_or(1000),
        )
        .await?;
        return Ok((StatusCode::CREATED, Json(target_view(&t, now_ms(), 0, 0))));
    }
    let e = service::add_target(
        &app,
        &c.identity,
        &c.workspace.id,
        &req.name,
        req.max_memory_mb.unwrap_or(2048),
        req.max_cpu_millis.unwrap_or(1000),
    )
    .await?;
    let mut v = target_view(&e.target, now_ms(), 0, 0);
    v.secret = Some(e.secret);
    Ok((StatusCode::CREATED, Json(v)))
}

#[utoipa::path(
    post, path = "/api/v1/workspaces/{ws}/compute/targets/{id}/secret", operation_id = "compute_rotate", tag = "compute", params(("ws" = String, Path, description = "A workspace id."), ("id" = String, Path)),
    summary = "Give the compute a new secret; the agent using the old one is turned away. Workspace admins.",
    responses((status = 200, description = "The new secret, once", body = ComputeTarget), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 403, description = "The caller lacks permission.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"))
)]
async fn rotate(State(app): State<Shared>, c: WsCtx) -> Result<Json<ComputeTarget>> {
    let e =
        service::new_secret(&app, &c.identity, &c.workspace.id, &param(&c.params, "id")?).await?;
    let mut v = target_view(&e.target, now_ms(), 0, 0);
    v.secret = Some(e.secret);
    Ok(Json(v))
}

#[utoipa::path(
    post, path = "/api/v1/workspaces/{ws}/compute/targets/{id}/start", operation_id = "compute_start", tag = "compute", params(("ws" = String, Path, description = "A workspace id."), ("id" = String, Path)),
    summary = "Start serverless compute now (it also starts when a statement arrives). Workspace admins. A machine is started on the machine itself.",
    responses((status = 204, description = "Done"), (status = 400, description = "The request is not valid.", body = Problem, content_type = "application/problem+json"), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 403, description = "The caller lacks permission.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"), (status = 503, description = "The service is not available.", body = Problem, content_type = "application/problem+json"))
)]
async fn start(State(app): State<Shared>, c: WsCtx) -> Result<StatusCode> {
    service::power(
        &app,
        &c.identity,
        &c.workspace.id,
        &param(&c.params, "id")?,
        true,
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    post, path = "/api/v1/workspaces/{ws}/compute/targets/{id}/stop", operation_id = "compute_stop", tag = "compute", params(("ws" = String, Path, description = "A workspace id."), ("id" = String, Path)),
    summary = "Stop serverless compute now (it also stops a minute after its last statement). Workspace admins.",
    responses((status = 204, description = "Done"), (status = 400, description = "The request is not valid.", body = Problem, content_type = "application/problem+json"), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 403, description = "The caller lacks permission.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"), (status = 503, description = "The service is not available.", body = Problem, content_type = "application/problem+json"))
)]
async fn stop(State(app): State<Shared>, c: WsCtx) -> Result<StatusCode> {
    service::power(
        &app,
        &c.identity,
        &c.workspace.id,
        &param(&c.params, "id")?,
        false,
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    delete, path = "/api/v1/workspaces/{ws}/compute/targets/{id}", operation_id = "compute_detach", tag = "compute", params(("ws" = String, Path, description = "A workspace id."), ("id" = String, Path)),
    summary = "Remove compute. What was waiting or running on it fails. Workspace admins.",
    responses((status = 204, description = "Removed"), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 403, description = "The caller lacks permission.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"))
)]
async fn detach(State(app): State<Shared>, c: WsCtx) -> Result<StatusCode> {
    service::remove_target(&app, &c.identity, &c.workspace.id, &param(&c.params, "id")?).await?;
    Ok(StatusCode::NO_CONTENT)
}

// ---- the agent's -------------------------------------------------------------------------------------------------

/// A compute agent, known by its secret.
pub struct Agent(pub TargetRow);

impl FromRequestParts<Shared> for Agent {
    type Rejection = Error;

    async fn from_request_parts(parts: &mut Parts, app: &Shared) -> Result<Self> {
        let secret = parts
            .headers
            .get(AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
            .ok_or(Error::Unauthorized)?;
        service::authenticate_agent(app, secret).await.map(Agent)
    }
}

#[derive(Deserialize)]
struct LeaseParams {
    wait_s: Option<u64>,
}

/// Waits up to twenty seconds for work (or as long as `wait_s` says, at most twenty-five), so an idle agent costs one request every
/// twenty seconds and hears of new work at once.
async fn lease(
    State(app): State<Shared>,
    Agent(target): Agent,
    Query(p): Query<LeaseParams>,
) -> Result<Response> {
    let deadline =
        tokio::time::Instant::now() + Duration::from_secs(p.wait_s.unwrap_or(20).min(25));
    loop {
        // Ask to be woken before looking, so work queued between the look and the wait is not missed.
        let queued = app.queued.notified();
        tokio::pin!(queued);
        queued.as_mut().enable();
        if let Some(l) = service::lease(&app, &target).await? {
            let mut spec = json_of(&l.run.spec);
            if let Some(o) = spec.as_object_mut() {
                o.remove("as");
            }
            let body = json!({
                "run": {"id": l.run.id, "kind": l.run.kind, "org_id": l.run.org_id, "target_id": l.run.target_id, "workspace_id": l.run.workspace_id, "spec": spec},
                "token": l.token,
                "limits": {"memory_mb": l.limits.memory_mb, "cpu_millis": l.limits.cpu_millis, "timeout_s": l.limits.timeout_s},
                "storage": l.storage,
                "secrets": l.secrets,
                "egress": l.egress,
            });
            return Ok(Json(body).into_response());
        }
        if tokio::time::Instant::now() >= deadline {
            return Ok(StatusCode::NO_CONTENT.into_response());
        }
        // New work wakes this at once; the short sleep is only a safety net (a lease that frees up, a missed wake).
        tokio::select! {
            () = &mut queued => {}
            () = tokio::time::sleep(Duration::from_millis(400)) => {}
        }
    }
}

#[derive(Deserialize)]
struct HeartbeatParams {
    #[serde(default)]
    ready: bool,
}

async fn heartbeat(
    State(app): State<Shared>,
    Agent(target): Agent,
    Path(id): Path<String>,
    Query(params): Query<HeartbeatParams>,
) -> Result<Json<Value>> {
    match service::heartbeat_agent(&app, &target, &id, params.ready).await? {
        Some(cancel) => Ok(Json(json!({"cancel": cancel}))),
        None => Err(Error::NotFound("this run is not yours any more".into())),
    }
}

async fn complete(
    State(app): State<Shared>,
    Agent(target): Agent,
    Path(id): Path<String>,
    body: Bytes,
) -> Result<StatusCode> {
    let report: Report = body_json(&body)?;
    service::complete(&app, &target, &id, report).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[must_use]
pub fn routes() -> Routes {
    Routes::new()
        .merge(super::secrets::routes())
        .merge(super::connections::api::routes())
        .merge(super::events::routes())
        .get("/api/v1/workspaces/{ws}/compute/targets", list_targets)
        .get("/api/v1/workspaces/{ws}/compute/providers", providers)
        .get("/api/v1/workspaces/{ws}/quota", get_quota)
        .put("/api/v1/workspaces/{ws}/quota", set_quota)
        .get(
            "/api/v1/workspaces/{ws}/catalogs/{catalog}/compute",
            catalog_policy,
        )
        .put(
            "/api/v1/workspaces/{ws}/catalogs/{catalog}/compute",
            set_catalog_policy,
        )
        .post("/api/v1/workspaces/{ws}/sql/statements", statement)
        .post("/api/v1/workspaces/{ws}/runs", submit_job)
        .post("/api/v1/workspaces/{ws}/imports", submit_import)
        .post(
            "/api/v1/workspaces/{ws}/tables/{id}/maintenance",
            submit_maintenance,
        )
        .get("/api/v1/workspaces/{ws}/runs", list_runs)
        .get("/api/v1/workspaces/{ws}/runs/{id}", get_run)
        .get("/api/v1/workspaces/{ws}/runs/{id}/result", get_result)
        .delete(
            "/api/v1/workspaces/{ws}/volumes/{id}/threads/{thread}",
            delete_thread,
        )
        .post("/api/v1/workspaces/{ws}/runs/{id}/cancel", cancel_run)
        .post("/api/v1/workspaces/{ws}/compute/targets", attach)
        .post(
            "/api/v1/workspaces/{ws}/compute/targets/{id}/secret",
            rotate,
        )
        .post("/api/v1/workspaces/{ws}/compute/targets/{id}/start", start)
        .post("/api/v1/workspaces/{ws}/compute/targets/{id}/stop", stop)
        .delete("/api/v1/workspaces/{ws}/compute/targets/{id}", detach)
        .post("/api/v1/agent/lease", lease)
        .post("/api/v1/agent/runs/{id}/heartbeat", heartbeat)
        .post("/api/v1/agent/runs/{id}/complete", complete)
}

/// This area's part of the `OpenAPI` document.
#[derive(OpenApi)]
#[openapi(
    paths(
        list_targets,
        providers,
        get_quota,
        set_quota,
        catalog_policy,
        set_catalog_policy,
        statement,
        submit_job,
        submit_import,
        submit_maintenance,
        list_runs,
        get_run,
        get_result,
        delete_thread,
        cancel_run,
        attach,
        rotate,
        start,
        stop,
        detach
    ),
    components(schemas(Problem))
)]
pub struct Doc;
