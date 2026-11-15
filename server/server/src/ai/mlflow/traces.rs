//! Traces through the gateway (proposal 0008): what the standard client sends for `@mlflow.trace` and what `GenAI` evaluation reads back.
//!
//! A trace belongs to an experiment and is private to the person who made it: reading one needs `SELECT` on its experiment **and** being
//! its creator or holding `MANAGE` there. A trace can show what a program read, so until its source is known it is not for everyone
//! who may read the experiment (amendment 2 of 0008). Its spans arrive as a file (`traces.json`) that `artifacts` reads, cleans and
//! keeps; everything else about it is metadata, which passes through here after the same checks.

use reqwest::Method;
use serde_json::{Value, json};

use super::{
    guard,
    model::{self, Op},
    service::{experiment_for, query_of, quietly_may, run_for, secure, send, text},
    store,
};
use crate::{
    governance::context::WsCtx,
    kernel::{
        authz::{Privilege, Target},
        error::{Error, Result},
        state::App,
    },
};

/// The most traces one request names, and the most a search returns.
const MAX_IDS: usize = 50;
const MAX_FOUND: usize = 100;

/// The experiment tag that turns on keeping what spans saw and returned. Off unless an owner sets it.
pub const CONTENT_TAG: &str = "loamz.trace_content";

fn missing() -> Error {
    Error::NotFound("not found".into())
}

/// Whether the caller may see this trace: its creator, or someone who manages its experiment.
pub(super) async fn may_see(
    app: &App,
    ctx: &WsCtx,
    experiment: &Target,
    trace: &str,
) -> Result<()> {
    let creator = store::created_by(app.db.pool(), &ctx.workspace.id, "trace", trace)
        .await?
        .ok_or_else(missing)?;
    if creator == ctx.identity.subject
        || quietly_may(app, ctx, Privilege::Manage, experiment).await?
    {
        Ok(())
    } else {
        Err(missing())
    }
}

/// Whether the experiment keeps the content of spans (its tag `loamz.trace_content` is `true`).
pub(super) async fn keeps_content(app: &App, experiment_id: &str) -> Result<bool> {
    let got = send(
        app,
        Method::GET,
        "api/2.0/mlflow/experiments/get",
        &[("experiment_id", experiment_id)],
        None,
    )
    .await?;
    Ok(got["experiment"]["tags"].as_array().is_some_and(|tags| {
        tags.iter()
            .any(|t| t["key"] == CONTENT_TAG && t["value"] == "true")
    }))
}

/// The trace, authorized as `need` on its experiment and as visible to the caller. Returns the experiment's securable.
async fn trace_for(app: &App, ctx: &WsCtx, trace: &str, need: Privilege) -> Result<String> {
    model::trace_id(trace).ok_or_else(missing)?;
    let sid = store::securable_of(app.db.pool(), &ctx.workspace.id, "trace", trace)
        .await?
        .ok_or_else(missing)?;
    // Whether a trace exists is for those who may see it: that is asked before the right to change it.
    let entry = secure(app, ctx, &sid, Privilege::Select).await?;
    let (_, target) = crate::governance::catalogs::service::target_in(
        app,
        &ctx.workspace.id,
        &ctx.workspace.org_id,
        &entry.id,
    )
    .await?;
    may_see(app, ctx, &target, trace).await?;
    if need != Privilege::Select {
        secure(app, ctx, &sid, need).await?;
    }
    Ok(sid)
}

fn pairs(query: &[(String, String)]) -> Vec<(&str, &str)> {
    query
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect()
}

fn ids_of(v: &Value) -> Vec<&str> {
    v.as_array()
        .map(|a| a.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default()
}

/// Does one trace request.
///
/// # Errors
/// Not allowed (or not there: the same answer), not valid, or `MLflow` could not do it.
#[allow(clippy::too_many_lines)]
pub(super) async fn handle(
    app: &App,
    ctx: &WsCtx,
    op: Op,
    path: &str,
    query: &[(String, String)],
    body: &Value,
) -> Result<Value> {
    match op {
        Op::TraceCreate => create(app, ctx, body).await,
        Op::TraceGet => {
            let id = model::trace_in_path(path)
                .or_else(|| query_of(query, "trace_id"))
                .ok_or_else(|| Error::Invalid("name the trace".into()))?;
            trace_for(app, ctx, id, Privilege::Select).await?;
            send(app, Method::GET, path, &pairs(query), None).await
        }
        Op::TraceBatchGet => {
            let wanted: Vec<&str> = query
                .iter()
                .filter(|(k, _)| k == "trace_ids")
                .map(|(_, v)| v.as_str())
                .collect();
            if wanted.is_empty() || wanted.len() > MAX_IDS {
                return Err(Error::Invalid(format!(
                    "name between 1 and {MAX_IDS} traces"
                )));
            }
            for id in &wanted {
                trace_for(app, ctx, id, Privilege::Select).await?;
            }
            send(app, Method::GET, path, &pairs(query), None).await
        }
        Op::TraceSearch => search(app, ctx, body).await,
        Op::TraceDelete => delete(app, ctx, body).await,
        Op::TraceLink => {
            let run = text(body, "run_id").ok_or_else(|| Error::Invalid("name the run".into()))?;
            let run_sid = run_for(app, ctx, run, Privilege::Modify).await?.id;
            let traces = ids_of(&body["trace_ids"]);
            if traces.is_empty() || traces.len() > MAX_IDS {
                return Err(Error::Invalid(format!(
                    "name between 1 and {MAX_IDS} traces"
                )));
            }
            for t in &traces {
                // A run and its traces belong together: the same experiment.
                if trace_for(app, ctx, t, Privilege::Modify).await? != run_sid {
                    return Err(missing());
                }
            }
            send(app, Method::POST, path, &[], Some(body)).await
        }
        Op::TraceSetTag | Op::TraceDeleteTag | Op::TraceAssess => {
            let id = model::trace_in_path(path).ok_or_else(missing)?;
            trace_for(app, ctx, id, Privilege::Modify).await?;
            let method = match op {
                Op::TraceSetTag => Method::PATCH,
                Op::TraceDeleteTag => Method::DELETE,
                _ => Method::POST,
            };
            // What is written is a tag or a judgment: the same rule as a trace's own text.
            let clean = if body.is_null() {
                None
            } else {
                let keep = false;
                let bytes =
                    serde_json::to_vec(body).map_err(|_| Error::Invalid("not JSON".into()))?;
                let scrubbed =
                    guard::scrub(&bytes, keep).map_err(|r| Error::Invalid(r.0.into()))?;
                Some(
                    serde_json::from_slice::<Value>(&scrubbed)
                        .map_err(|_| Error::Invalid("not JSON".into()))?,
                )
            };
            send(app, method, path, &pairs(query), clean.as_ref()).await
        }
        _ => Err(missing()),
    }
}

/// Makes a trace the caller's, or confirms it already is: the first person to send anything for a trace id (its spans over OTLP, or its
/// record) owns it, and the same person may keep adding to it. Another person, or another experiment, is told it is not there.
pub(super) async fn claim(app: &App, ctx: &WsCtx, id: &str, securable: &str) -> Result<()> {
    let pool = app.db.pool();
    if store::insert_new(
        pool,
        &ctx.workspace.id,
        "trace",
        id,
        securable,
        &ctx.identity.subject,
    )
    .await?
    {
        return Ok(());
    }
    let by = store::created_by(pool, &ctx.workspace.id, "trace", id).await?;
    let at = store::securable_of(pool, &ctx.workspace.id, "trace", id).await?;
    if by.as_deref() == Some(ctx.identity.subject.as_str()) && at.as_deref() == Some(securable) {
        Ok(())
    } else {
        Err(missing())
    }
}

/// The experiment a new trace says it belongs to, with the caller's right to write there.
async fn create(app: &App, ctx: &WsCtx, body: &Value) -> Result<Value> {
    let info = &body["trace"]["trace_info"];
    let experiment = info["trace_location"]["mlflow_experiment"]["experiment_id"]
        .as_str()
        .ok_or_else(|| Error::Invalid("name the experiment the trace belongs to".into()))?;
    let sec = experiment_for(app, ctx, experiment, Privilege::Modify).await?;
    // The trace's own record is cleaned like its spans: no secrets, and no previews of content unless the experiment keeps it.
    let keep = keeps_content(app, experiment).await?;
    let bytes = serde_json::to_vec(body).map_err(|_| Error::Invalid("not JSON".into()))?;
    let scrubbed = guard::scrub(&bytes, keep).map_err(|r| Error::Invalid(r.0.into()))?;
    let clean: Value =
        serde_json::from_slice(&scrubbed).map_err(|_| Error::Invalid("not JSON".into()))?;
    // The trace is the caller's before upstream hears of it: spans may have come first (the client sends them over OTLP, then the
    // record), and nobody else's trace may be overwritten by naming its id.
    if let Some(id) = info["trace_id"].as_str() {
        claim(app, ctx, model::trace_id(id).ok_or_else(missing)?, &sec.id).await?;
    }
    let made = send(
        app,
        Method::POST,
        "api/3.0/mlflow/traces",
        &[],
        Some(&clean),
    )
    .await?;
    let id = made["trace"]["trace_info"]["trace_id"]
        .as_str()
        .and_then(model::trace_id)
        .ok_or_else(|| Error::Internal("MLflow made a trace without an id".into()))?
        .to_owned();
    claim(app, ctx, &id, &sec.id).await?;
    Ok(made)
}

/// Traces of experiments the caller may read, and only those they may see: no total and no next-page token, as for experiments.
async fn search(app: &App, ctx: &WsCtx, body: &Value) -> Result<Value> {
    let mut locations = Vec::new();
    let mut experiments = Vec::new();
    for loc in body["locations"].as_array().map_or(&[][..], Vec::as_slice) {
        let id = loc["mlflow_experiment"]["experiment_id"]
            .as_str()
            .ok_or_else(|| Error::Invalid("a location is an experiment".into()))?;
        experiment_for(app, ctx, id, Privilege::Select).await?;
        experiments.push(id.to_owned());
        locations
            .push(json!({"type": "MLFLOW_EXPERIMENT", "mlflow_experiment": {"experiment_id": id}}));
    }
    if locations.is_empty() || locations.len() > 100 {
        return Err(Error::Invalid("name between 1 and 100 experiments".into()));
    }
    if !body["page_token"].is_null() {
        return Err(Error::Invalid(
            "traces are searched without page tokens".into(),
        ));
    }
    let want = body["max_results"]
        .as_u64()
        .map_or(MAX_FOUND, |n| usize::try_from(n).unwrap_or(MAX_FOUND))
        .clamp(1, MAX_FOUND);
    let mut upstream = json!({"locations": locations, "max_results": MAX_FOUND});
    for key in ["filter", "order_by"] {
        if !body[key].is_null() {
            upstream[key] = body[key].clone();
        }
    }
    // Ask for pages until the person has enough of their own: in a shared experiment the newest hundred may be someone else's.
    let mut kept: Vec<Value> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut token: Option<String> = None;
    for _ in 0..model::MAX_PAGES {
        let mut page = upstream.clone();
        if let Some(t) = &token {
            page["page_token"] = json!(t);
        }
        let found = send(
            app,
            Method::POST,
            "api/3.0/mlflow/traces/search",
            &[],
            Some(&page),
        )
        .await?;
        let traces = found["traces"].as_array().map_or(&[][..], Vec::as_slice);
        let mut fresh = false;
        for t in traces {
            let Some(id) = t["trace_id"]
                .as_str()
                .or_else(|| t["trace_info"]["trace_id"].as_str())
            else {
                continue;
            };
            if !seen.insert(id.to_owned()) {
                continue;
            }
            fresh = true;
            if trace_for(app, ctx, id, Privilege::Select).await.is_ok() {
                kept.push(t.clone());
                if kept.len() == want {
                    return Ok(json!({"traces": kept}));
                }
            }
        }
        token = found["next_page_token"]
            .as_str()
            .filter(|t| !t.is_empty())
            .map(str::to_owned);
        if token.is_none() || !fresh {
            break;
        }
    }
    Ok(json!({"traces": kept}))
}

/// Deletes named traces only (never "all older than"): each must be the caller's to change.
async fn delete(app: &App, ctx: &WsCtx, body: &Value) -> Result<Value> {
    for refused in ["max_timestamp_millis", "max_traces"] {
        if !body[refused].is_null() {
            return Err(Error::Invalid("name the traces to delete".into()));
        }
    }
    let experiment =
        text(body, "experiment_id").ok_or_else(|| Error::Invalid("name the experiment".into()))?;
    let wanted = experiment_for(app, ctx, experiment, Privilege::Modify)
        .await?
        .id;
    let ids = ids_of(&body["request_ids"]);
    if ids.is_empty() || ids.len() > MAX_IDS {
        return Err(Error::Invalid(format!(
            "name between 1 and {MAX_IDS} traces"
        )));
    }
    for id in &ids {
        if trace_for(app, ctx, id, Privilege::Modify).await? != wanted {
            return Err(missing());
        }
    }
    let owned: Vec<String> = ids.iter().map(|s| (*s).to_owned()).collect();
    // Its files first (ours, and safe to repeat), then upstream, then the map.
    super::artifacts::forget_runs(app, &owned).await?;
    let done = send(
        app,
        Method::POST,
        "api/2.0/mlflow/traces/delete-traces",
        &[],
        Some(body),
    )
    .await?;
    for id in &ids {
        store::forget_object(app.db.pool(), &ctx.workspace.id, "trace", id).await?;
    }
    Ok(done)
}
