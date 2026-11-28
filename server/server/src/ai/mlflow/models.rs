//! Logged models: what `MLflow` 3's `log_model` makes before a version exists (`m-…`). The model belongs to an experiment, so its rights are the
//! experiment's: creating, changing and uploading need MODIFY, reading needs SELECT, and a caller who may not see the experiment finds no
//! model. `MLflow` keeps the record (name, params, tags, status); the files are the gateway's (`artifacts.rs`, under `models/<m-id>/`).
//!
//! A model is open (PENDING) while its files arrive. Finalizing it READY is a mark in our own table, written in one transaction with its audit
//! entry and taking turns with every upload on the model's row: from then on its files do not change, so what a version names is what it was.

use reqwest::Method;
use serde_json::{Value, json};

use super::{
    artifacts,
    model::{self, Op},
    service::{experiment_for, query_of, run_for, secure, send, text},
    store,
};
use crate::{
    governance::{
        audit::{model::Who, service::Uow},
        catalogs::model::Securable,
        context::WsCtx,
    },
    kernel::{
        authz::Privilege,
        error::{Error, Result},
        state::App,
    },
};

fn missing() -> Error {
    super::service::missing()
}

const MODELS: &str = "api/2.0/mlflow/logged-models";

/// The most experiments one search may name, as for runs.
const MAX_EXPERIMENTS: usize = 100;

use model::{FAILED, READY};

/// The experiment a logged model is in, with the caller's right to do `need` on it checked. An id that is not in the map (another
/// workspace's, or never made here) and one the caller may not see answer the same.
pub(super) async fn logged_model_for(
    app: &App,
    ctx: &WsCtx,
    model_id: &str,
    need: Privilege,
) -> Result<Securable> {
    let sid = store::securable_of(app.db.pool(), &ctx.workspace.id, "logged_model", model_id)
        .await?
        .ok_or_else(missing)?;
    secure(app, ctx, &sid, need).await
}

fn id_of(path: &str) -> Result<&str> {
    model::logged_model_in_path(path).ok_or_else(missing)
}

pub(super) async fn handle(
    app: &App,
    ctx: &WsCtx,
    op: Op,
    path: &str,
    query: &[(String, String)],
    body: &Value,
) -> Result<Value> {
    match op {
        Op::LoggedModelCreate => create(app, ctx, body).await,
        Op::LoggedModelSearch => search(app, ctx, body).await,
        Op::RunLogOutputs => run_outputs(app, ctx, body).await,
        Op::LoggedModelGet => get(app, ctx, id_of(path)?).await,
        Op::LoggedModelFinalize => finalize(app, ctx, id_of(path)?, body).await,
        Op::LoggedModelDelete => delete(app, ctx, id_of(path)?).await,
        Op::LoggedModelSetTags | Op::LoggedModelDeleteTag | Op::LoggedModelParams => {
            change(app, ctx, op, path, body).await
        }
        Op::LoggedModelFiles => files(app, ctx, id_of(path)?, query).await,
        _ => Err(missing()),
    }
}

async fn create(app: &App, ctx: &WsCtx, body: &Value) -> Result<Value> {
    let eid =
        text(body, "experiment_id").ok_or_else(|| Error::Invalid("name the experiment".into()))?;
    let sec = experiment_for(app, ctx, eid, Privilege::Modify).await?;
    if let Some(run) = text(body, "source_run_id") {
        // A run of another experiment, and one that does not exist, are the same answer.
        let of = store::securable_of(app.db.pool(), &ctx.workspace.id, "run", run).await?;
        if of.as_deref() != Some(sec.id.as_str()) {
            return Err(missing());
        }
    }
    let mut upstream = json!({"experiment_id": eid});
    for key in ["name", "model_type", "source_run_id", "params", "tags"] {
        if !body[key].is_null() {
            upstream[key] = body[key].clone();
        }
    }
    let made = send(app, Method::POST, MODELS, &[], Some(&upstream)).await?;
    let id = text(&made["model"]["info"], "model_id")
        .ok_or_else(|| Error::Internal("MLflow made a model without an id".into()))?
        .to_owned();
    if let Err(e) = record_create(app, ctx, &sec, &id).await {
        // Nothing here knows the model, so nobody could reach it: take it back from MLflow.
        let _ = send(app, Method::DELETE, &format!("{MODELS}/{id}"), &[], None).await;
        return Err(e);
    }
    Ok(made)
}

/// Remembers the model against its experiment, and says so in the audit log: one transaction.
async fn record_create(app: &App, ctx: &WsCtx, sec: &Securable, id: &str) -> Result<()> {
    let mut uow = Uow::begin(app).await?;
    store::insert(
        &mut *uow.tx,
        &ctx.workspace.id,
        "logged_model",
        id,
        &sec.id,
        &ctx.identity.subject,
    )
    .await?;
    uow.audit(
        &ctx.workspace.org_id,
        &Who::of(&ctx.identity),
        "mlflow.model.create",
        &format!("experiment {} model {id}", sec.id),
        "ok",
    )
    .await?;
    uow.commit().await
}

async fn get(app: &App, ctx: &WsCtx, id: &str) -> Result<Value> {
    let sec = logged_model_for(app, ctx, id, Privilege::Select).await?;
    let v = send(app, Method::GET, &format!("{MODELS}/{id}"), &[], None).await?;
    in_experiment(app, ctx, &sec, &v).await?;
    Ok(v)
}

/// What `MLflow` answers about a model is about the experiment the map says it is in.
async fn in_experiment(app: &App, ctx: &WsCtx, sec: &Securable, answer: &Value) -> Result<()> {
    let upstream = store::upstream_of(app.db.pool(), &ctx.workspace.id, "experiment", &sec.id)
        .await?
        .ok_or_else(missing)?;
    if answer["model"]["info"]["experiment_id"].as_str() != Some(upstream.as_str()) {
        return Err(Error::Internal("the model map and MLflow disagree".into()));
    }
    Ok(())
}

fn status_of(v: &Value) -> Result<i64> {
    model::finalize_status(v)
        .ok_or_else(|| Error::Invalid("finalize a model as READY (2) or failed (3)".into()))
}

async fn finalize(app: &App, ctx: &WsCtx, id: &str, body: &Value) -> Result<Value> {
    let sec = logged_model_for(app, ctx, id, Privilege::Modify).await?;
    if text(body, "model_id").is_some_and(|b| b != id) {
        return Err(Error::Invalid("model_id differs from the address".into()));
    }
    let status = status_of(&body["status"])?;
    if status == READY {
        // What a version is made from is a model with its description.
        let held = store::artifacts_under(app.db.pool(), &ctx.workspace.id, id, "MLmodel").await?;
        if !held.iter().any(|a| a.path == "MLmodel") {
            return Err(Error::Invalid(
                "a model is READY when its MLmodel file is uploaded".into(),
            ));
        }
    }
    {
        let mut uow = Uow::begin(app).await?;
        if !store::lock_run(&mut uow.tx, &ctx.workspace.id, id).await? {
            return Err(missing());
        }
        if store::model_is_deleting(&mut *uow.tx, &ctx.workspace.id, id).await? {
            return Err(missing());
        }
        let ready = store::model_is_ready(&mut *uow.tx, &ctx.workspace.id, id).await?;
        if status == READY && !ready {
            let (_, _, arriving) = store::usage(&mut uow.tx, &ctx.workspace.id, id).await?;
            if arriving > 0 {
                return Err(Error::Invalid(
                    "files of this model are still arriving".into(),
                ));
            }
            store::insert(
                &mut *uow.tx,
                &ctx.workspace.id,
                store::MODEL_READY,
                id,
                &sec.id,
                &ctx.identity.subject,
            )
            .await?;
        } else if status == FAILED && ready {
            return Err(Error::Invalid(
                "a finished model cannot be marked failed".into(),
            ));
        }
        uow.audit(
            &ctx.workspace.org_id,
            &Who::of(&ctx.identity),
            "mlflow.model.finalize",
            &format!("experiment {} model {id}", sec.id),
            if status == READY { "ready" } else { "failed" },
        )
        .await?;
        uow.commit().await?;
    }
    // Our mark is the one that counts; MLflow is told after, and a retry tells it again.
    let mut v = send(
        app,
        Method::PATCH,
        &format!("{MODELS}/{id}"),
        &[],
        Some(&json!({"model_id": id, "status": status})),
    )
    .await?;
    in_experiment(app, ctx, &sec, &v).await?;
    v["model"]["info"]["model_id"] = json!(id);
    Ok(v)
}

/// Deletes an unfinished model. First it is closed (no more files, never READY); then its bytes and `MLflow`'s record go; then the rows, with
/// the audit entry. If a step in the middle fails the model is still here, closed, and deleting it again finishes the job.
async fn delete(app: &App, ctx: &WsCtx, id: &str) -> Result<Value> {
    let sec = logged_model_for(app, ctx, id, Privilege::Modify).await?;
    close(app, ctx, &sec, id).await?;
    match send(app, Method::DELETE, &format!("{MODELS}/{id}"), &[], None).await {
        Ok(_) | Err(Error::NotFound(_)) => {}
        Err(e) => return Err(e),
    }
    let held = store::artifacts_of_run(app.db.pool(), id).await?;
    artifacts::delete_objects(app, &held).await?;
    let mut uow = Uow::begin(app).await?;
    store::forget_model(&mut uow.tx, &ctx.workspace.id, id).await?;
    uow.audit(
        &ctx.workspace.org_id,
        &Who::of(&ctx.identity),
        "mlflow.model.delete",
        &format!("experiment {} model {id}", sec.id),
        "ok",
    )
    .await?;
    uow.commit().await?;
    Ok(json!({}))
}

async fn close(app: &App, ctx: &WsCtx, sec: &Securable, id: &str) -> Result<()> {
    let mut uow = Uow::begin(app).await?;
    if !store::lock_run(&mut uow.tx, &ctx.workspace.id, id).await? {
        return Err(missing());
    }
    if store::model_is_ready(&mut *uow.tx, &ctx.workspace.id, id).await? {
        return Err(Error::Invalid(
            "a finished model stays: a version may name it. It goes with its experiment".into(),
        ));
    }
    let (_, _, arriving) = store::usage(&mut uow.tx, &ctx.workspace.id, id).await?;
    if arriving > 0 {
        return Err(Error::Invalid(
            "files of this model are still arriving".into(),
        ));
    }
    if store::model_is_deleting(&mut *uow.tx, &ctx.workspace.id, id).await? {
        return Ok(());
    }
    store::insert(
        &mut *uow.tx,
        &ctx.workspace.id,
        store::MODEL_DELETING,
        id,
        &sec.id,
        &ctx.identity.subject,
    )
    .await?;
    uow.audit(
        &ctx.workspace.org_id,
        &Who::of(&ctx.identity),
        "mlflow.model.delete",
        &format!("experiment {} model {id}", sec.id),
        "started",
    )
    .await?;
    uow.commit().await
}

/// Tags and params: changes to the record that anyone who may modify the experiment may make, each in the audit log.
async fn change(app: &App, ctx: &WsCtx, op: Op, path: &str, body: &Value) -> Result<Value> {
    let id = id_of(path)?;
    let sec = logged_model_for(app, ctx, id, Privilege::Modify).await?;
    let (method, tail, upstream, action) = match op {
        Op::LoggedModelSetTags => {
            if !body["tags"].is_array() {
                return Err(Error::Invalid("send tags as a list".into()));
            }
            (
                Method::PATCH,
                "tags".to_owned(),
                json!({"tags": body["tags"]}),
                "mlflow.model.tag",
            )
        }
        Op::LoggedModelDeleteTag => {
            let key = model::tag_in_path(path).ok_or_else(missing)?;
            (
                Method::DELETE,
                format!("tags/{}", key.replace(' ', "%20")),
                Value::Null,
                "mlflow.model.untag",
            )
        }
        _ => {
            if !body["params"].is_array() {
                return Err(Error::Invalid("send params as a list".into()));
            }
            (
                Method::POST,
                "params".to_owned(),
                json!({"model_id": id, "params": body["params"]}),
                "mlflow.model.params",
            )
        }
    };
    let sent = (!upstream.is_null()).then_some(&upstream);
    let v = send(app, method, &format!("{MODELS}/{id}/{tail}"), &[], sent).await?;
    crate::governance::audit::service::record(
        app,
        &ctx.workspace.org_id,
        &Who::of(&ctx.identity),
        action,
        &format!("experiment {} model {id}", sec.id),
        "ok",
    )
    .await?;
    Ok(v)
}

/// A model's files, from the gateway's own record of them (`MLflow`'s storage holds none).
async fn files(app: &App, ctx: &WsCtx, id: &str, query: &[(String, String)]) -> Result<Value> {
    let sec = logged_model_for(app, ctx, id, Privilege::Select).await?;
    let experiment = store::upstream_of(app.db.pool(), &ctx.workspace.id, "experiment", &sec.id)
        .await?
        .ok_or_else(missing)?;
    let dir = query_of(query, "artifact_directory_path");
    if dir.is_some_and(|d| !model::valid_artifact_path(d)) {
        return Err(missing());
    }
    let root = format!("{experiment}/models/{id}/artifacts");
    let at = match dir {
        Some(d) => format!("{root}/{d}"),
        None => root,
    };
    let listed = artifacts::list(app, ctx, &[("path".to_owned(), at)]).await?;
    let found = send(app, Method::GET, &format!("{MODELS}/{id}"), &[], None).await?;
    let mut out = Vec::new();
    for mut f in listed["files"].as_array().cloned().unwrap_or_default() {
        // MLflow names a file by its path below the model's root.
        if let (Some(d), Some(name)) = (dir, f["path"].as_str()) {
            f["path"] = json!(format!("{d}/{name}"));
        }
        out.push(f);
    }
    Ok(json!({"root_uri": found["model"]["info"]["artifact_uri"], "files": out}))
}

/// The models of experiments the caller may read: every experiment named must be one, or the whole request is not there.
async fn search(app: &App, ctx: &WsCtx, body: &Value) -> Result<Value> {
    let ids: Vec<&str> = body["experiment_ids"]
        .as_array()
        .map(|a| a.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    if ids.is_empty() || ids.len() > MAX_EXPERIMENTS {
        return Err(Error::Invalid("name between 1 and 100 experiments".into()));
    }
    for id in &ids {
        experiment_for(app, ctx, id, Privilege::Select).await?;
    }
    let mut upstream = json!({"experiment_ids": ids});
    for key in [
        "filter",
        "datasets",
        "max_results",
        "order_by",
        "page_token",
    ] {
        if !body[key].is_null() {
            upstream[key] = body[key].clone();
        }
    }
    let mut v = send(
        app,
        Method::POST,
        &format!("{MODELS}/search"),
        &[],
        Some(&upstream),
    )
    .await?;
    // Only what this workspace made, in the experiments asked for.
    let mut kept = Vec::new();
    for m in v["models"].as_array().cloned().unwrap_or_default() {
        let known = match (
            m["info"]["model_id"].as_str(),
            m["info"]["experiment_id"].as_str(),
        ) {
            (Some(id), Some(exp)) if ids.contains(&exp) => {
                store::securable_of(app.db.pool(), &ctx.workspace.id, "logged_model", id)
                    .await?
                    .is_some()
            }
            _ => false,
        };
        if known {
            kept.push(m);
        }
    }
    v["models"] = Value::Array(kept);
    Ok(v)
}

/// A run records the models it made: the run and every model named must be in one experiment.
async fn run_outputs(app: &App, ctx: &WsCtx, body: &Value) -> Result<Value> {
    let run = text(body, "run_id").ok_or_else(|| Error::Invalid("name the run".into()))?;
    let sec = run_for(app, ctx, run, Privilege::Modify).await?;
    let named = body["models"]
        .as_array()
        .ok_or_else(|| Error::Invalid("send models as a list".into()))?;
    for m in named {
        let id = text(m, "model_id").ok_or_else(|| Error::Invalid("name the model".into()))?;
        same_experiment(app, ctx, &sec, id).await?;
    }
    send(
        app,
        Method::POST,
        "api/2.0/mlflow/runs/outputs",
        &[],
        Some(&json!({"run_id": run, "models": named})),
    )
    .await
}

async fn same_experiment(app: &App, ctx: &WsCtx, sec: &Securable, model_id: &str) -> Result<()> {
    let of =
        store::securable_of(app.db.pool(), &ctx.workspace.id, "logged_model", model_id).await?;
    if of.as_deref() == Some(sec.id.as_str()) {
        Ok(())
    } else {
        Err(missing())
    }
}

/// Metrics and inputs a run logs may name a logged model: it must be a model of the run's own experiment, never another's.
pub(super) async fn check_links(
    app: &App,
    ctx: &WsCtx,
    sec: &Securable,
    body: &Value,
) -> Result<()> {
    let mut named: Vec<&str> = Vec::new();
    if let Some(id) = text(body, "model_id") {
        named.push(id);
    }
    for list in ["metrics", "models"] {
        for item in body[list].as_array().map(Vec::as_slice).unwrap_or_default() {
            if let Some(id) = text(item, "model_id") {
                named.push(id);
            }
        }
    }
    for id in named {
        same_experiment(app, ctx, sec, id).await?;
    }
    Ok(())
}
