//! The files of a run, a trace or a logged model: what the standard `mlflow` client uploads with `log_artifact` and reads with `download_artifacts`. The gateway
//! authorizes each call as the caller and keeps the bytes in the catalog's own storage, under `mlflow/<experiment>/<run>/`, a folder no
//! table or volume credential covers. `MLflow` itself never sees these requests.
//!
//! An upload is a small state machine that a crash can stop anywhere:
//! 1. **reserved**: the run's quota is held (rows, bytes, concurrency) in one transaction, and the bytes stream to a temporary key;
//! 2. **publishing**: the temporary key is complete; the file is copied over its name;
//! 3. done: the file is counted, the reservation is gone and the audit entry is written, in one transaction; the temporary key goes.
//!
//! A reservation that outlives its time is finished or removed by [`sweep`], so a crash leaves no half file and no held quota.
//! Providers keep unfinished multipart uploads until told otherwise: a bucket needs a lifecycle rule that aborts them after a day
//! (the deploy role sets it).

use std::time::Duration;

use axum::body::Body;
use futures_util::StreamExt;
use serde_json::{Value, json};

use super::{
    model::{self, ArtifactPath, Holder},
    service::{missing, query_of},
    store::{self, Artifact, Upload},
};
use crate::{
    governance::{
        audit::{model::Who, service as audit, service::Uow},
        catalogs::{model::Kind, service as catalogs},
        context::WsCtx,
        iam::service as iam,
    },
    kernel::{
        authz::Privilege,
        error::{Error, Result},
        new_id, now_ms,
        state::{App, Shared},
    },
};

/// One file, one run, one concurrent upload set, one listing.
pub const MAX_FILE: u64 = 256 * 1024 * 1024;
pub const MAX_RUN_BYTES: i64 = 1024 * 1024 * 1024;
pub const MAX_RUN_FILES: i64 = 2000;
pub const MAX_CONCURRENT: i64 = 4;
pub const MAX_LISTING: usize = 1000;
/// How long an upload may take before it is treated as abandoned.
const UPLOAD_LIFE_MS: i64 = 15 * 60 * 1000;

/// Where a run's files are, once the caller's right to them is checked.
struct Home {
    folder: String,
    label: String,
    experiment: String,
    /// The run's id, the trace's (`tr-…`) or the logged model's (`m-…`).
    run: String,
    holder: Holder,
}

impl Home {
    fn key(&self, path: &str) -> String {
        file_key(&self.experiment, &self.run, path)
    }

    fn is_trace(&self) -> bool {
        self.holder == Holder::Trace
    }
}

/// Where a file is kept: under the experiment, in its run's folder, in `traces/<trace>/` for a trace or in `models/<m-id>/` for a logged
/// model. The ids cannot be mistaken for each other: a run's is 32 hex digits, the others start with `tr-` and `m-`.
fn file_key(experiment: &str, holder: &str, path: &str) -> String {
    if holder.starts_with("tr-") {
        format!("mlflow/{experiment}/traces/{holder}/{path}")
    } else if holder.starts_with("m-") {
        format!("mlflow/{experiment}/models/{holder}/{path}")
    } else {
        format!("mlflow/{experiment}/{holder}/{path}")
    }
}

/// The one file a trace keeps, and the most it may be.
const TRACE_FILE: &str = "traces.json";
const MAX_TRACE: u64 = 4 * 1024 * 1024;

async fn home(app: &App, ctx: &WsCtx, address: &ArtifactPath<'_>, need: Privilege) -> Result<Home> {
    let ws = &ctx.workspace.id;
    let org = &ctx.workspace.org_id;
    let experiment =
        super::store::securable_of(app.db.pool(), ws, "experiment", address.experiment)
            .await?
            .ok_or_else(missing)?;
    let kind = match address.holder {
        Holder::Run => "run",
        Holder::Trace => "trace",
        Holder::Model => "logged_model",
    };
    let run = super::store::securable_of(app.db.pool(), ws, kind, address.run)
        .await?
        .ok_or_else(missing)?;
    // A run that is not in the experiment named is another's: the same answer as no such file.
    if experiment != run {
        return Err(missing());
    }
    let (entry, target) = catalogs::target_in(app, ws, org, &experiment).await?;
    if entry.kind != Kind::Experiment {
        return Err(missing());
    }
    if address.holder == Holder::Trace {
        // Whether a trace exists is for those who may see it: ask that before asking for the right to change it.
        iam::require(
            app,
            &ctx.identity,
            org,
            &ctx.sides,
            Privilege::Select,
            &target,
        )
        .await?;
        super::traces::may_see(app, ctx, &target, address.run).await?;
    }
    iam::require(app, &ctx.identity, org, &ctx.sides, need, &target).await?;
    // An experiment has no folder of its own: its files go in its catalog's root.
    let (schema, _) = catalogs::target_in(app, ws, org, &entry.parent_id).await?;
    Ok(Home {
        folder: schema.folder,
        label: target.label,
        experiment: address.experiment.to_owned(),
        run: address.run.to_owned(),
        holder: address.holder,
    })
}

fn address<'a>(ctx: &WsCtx, path: &'a str, listing: bool) -> Result<ArtifactPath<'a>> {
    model::unscoped(&ctx.workspace.id, path)
        .and_then(|plain| model::artifact_path(plain, listing))
        .ok_or_else(missing)
}

pub(super) fn file_error(error: loamz_lake::files::FileError) -> Error {
    match error {
        loamz_lake::files::FileError::BadPath(_) => missing(),
        other => other.into(),
    }
}

/// The files and folders directly under a folder of a run: `{"files": [{"path", "is_dir", "file_size"}]}`, names relative to it.
///
/// # Errors
/// Not allowed (or not there: the same answer).
async fn skill_artifact_path(app: &App, ctx: &WsCtx, path: &str) -> Result<Option<String>> {
    let Some(rest) = path.strip_prefix("skills/") else {
        return Ok(None);
    };
    if rest.split('/').any(|s| s == ".." || s == ".") {
        return Err(Error::Invalid("invalid artifact path".into()));
    }
    let (given, tail) = if let Some(after_at) = rest.strip_prefix('@') {
        let (org, more) = after_at.split_once('/').ok_or_else(missing)?;
        let (name, t) = match more.split_once('/') {
            Some((n, t)) => (n, format!("/{t}")),
            None => (more, String::new()),
        };
        let len = 1 + org.len() + 1 + name.len();
        (&rest[..len], t)
    } else {
        match rest.split_once('/') {
            Some((n, t)) => (n, format!("/{t}")),
            None => (rest, String::new()),
        }
    };
    super::skills::skill_for(app, ctx, given, Privilege::Select).await?;
    let up = if let Some(after_at) = given.strip_prefix('@') {
        let (org, name) = after_at.split_once('/').ok_or_else(missing)?;
        format!(
            "skills/@{}/{name}{tail}",
            super::native::up_name(&ctx.workspace.id, org)
        )
    } else {
        format!(
            "skills/{}{tail}",
            super::native::up_name(&ctx.workspace.id, given)
        )
    };
    Ok(Some(up))
}

pub async fn list(app: &App, ctx: &WsCtx, query: &[(String, String)]) -> Result<Value> {
    let given = query_of(query, "path").ok_or_else(missing)?;
    if let Some(up) = skill_artifact_path(app, ctx, given).await? {
        return super::service::send(
            app,
            reqwest::Method::GET,
            "api/2.0/mlflow-artifacts/artifacts",
            &[("path", up.as_str())],
            None,
        )
        .await;
    }
    let at = address(ctx, given, true)?;
    let home = home(app, ctx, &at, Privilege::Select).await?;
    let under = at.path;
    let all = store::artifacts_under(app.db.pool(), &ctx.workspace.id, &home.run, under).await?;
    let mut seen: Vec<(String, bool, i64)> = Vec::new();
    for a in all {
        let Some(rest) = (if under.is_empty() {
            Some(a.path.as_str())
        } else {
            a.path.strip_prefix(&format!("{under}/"))
        }) else {
            continue;
        };
        let (name, is_dir) = match rest.split_once('/') {
            Some((dir, _)) => (dir.to_owned(), true),
            None => (rest.to_owned(), false),
        };
        if !seen.iter().any(|(n, d, _)| *n == name && *d == is_dir) {
            seen.push((name, is_dir, a.bytes));
        }
    }
    seen.truncate(MAX_LISTING);
    let files: Vec<Value> = seen
        .into_iter()
        .map(|(name, is_dir, bytes)| {
            if is_dir {
                json!({"path": name, "is_dir": true})
            } else {
                json!({"path": name, "is_dir": false, "file_size": bytes})
            }
        })
        .collect();
    Ok(json!({"files": files}))
}

/// A file, to be sent as it is: never read by us, never served as a page.
///
/// # Errors
/// Not allowed, not there.
pub async fn get(app: &App, ctx: &WsCtx, path: &str) -> Result<(Body, u64)> {
    if let Some(up) = skill_artifact_path(app, ctx, path).await? {
        let (status, _, bytes) =
            super::service::fetch_raw(app, &format!("api/2.0/mlflow-artifacts/artifacts/{up}"))
                .await?;
        if status >= 400 {
            return Err(missing());
        }
        let len = bytes.len() as u64;
        return Ok((Body::from(bytes), len));
    }
    let at = address(ctx, path, false)?;
    let home = home(app, ctx, &at, Privilege::Select).await?;
    let known = store::artifacts_under(app.db.pool(), &ctx.workspace.id, &home.run, at.path)
        .await?
        .into_iter()
        .any(|a| a.path == at.path);
    if !known {
        return Err(missing());
    }
    let (file, size) = app
        .places
        .open(&home.folder, &home.key(at.path))
        .await
        .map_err(file_error)?;
    audit::record(
        app,
        &ctx.workspace.org_id,
        &Who::of(&ctx.identity),
        "mlflow.artifact.read",
        &format!("{}/{}/{}", home.label, home.run, at.path),
        "ok",
    )
    .await?;
    Ok((Body::from_stream(file), size))
}

/// Holds the run's quota for an upload, or refuses: all in one transaction that takes the run's row first.
async fn reserve(app: &App, up: &Upload) -> Result<()> {
    let mut uow = Uow::begin(app).await?;
    if !store::lock_run(&mut uow.tx, &up.workspace_id, &up.run_id).await? {
        return Err(missing());
    }
    // A model that was finalized READY is what a version may name: its files do not change any more.
    if up.run_id.starts_with("m-") {
        if store::model_is_ready(&mut *uow.tx, &up.workspace_id, &up.run_id).await? {
            return Err(Error::Invalid(
                "this model is finished: its files cannot change any more".into(),
            ));
        }
        if store::model_is_deleting(&mut *uow.tx, &up.workspace_id, &up.run_id).await? {
            return Err(missing());
        }
    }
    let (files, bytes, uploading) = store::usage(&mut uow.tx, &up.workspace_id, &up.run_id).await?;
    if files + 1 > MAX_RUN_FILES || bytes + up.bytes > MAX_RUN_BYTES {
        return Err(Error::TooLarge);
    }
    if uploading >= MAX_CONCURRENT {
        return Err(Error::TooManyRequests(
            "this run is already receiving as many files as it may at once".into(),
        ));
    }
    // The same name already on its way: the client may try again once that one is done.
    if store::uploading(&mut uow.tx, &up.workspace_id, &up.run_id, &up.path).await? {
        return Err(Error::Conflict(
            "that file is being uploaded; try again in a moment".into(),
        ));
    }
    let now = now_ms();
    store::insert_upload(&mut uow.tx, up, now, now + UPLOAD_LIFE_MS).await?;
    uow.commit().await
}

/// Counts a completed file, ends its reservation and records it, together.
async fn complete(app: &App, up: &Upload, who: &Who, label: &str) -> Result<()> {
    let mut uow = Uow::begin(app).await?;
    let target = target_key(up);
    store::put_artifact(&mut uow.tx, up, &target, now_ms()).await?;
    store::delete_upload(&mut *uow.tx, &up.id).await?;
    uow.audit(
        &up.org_id,
        who,
        "mlflow.artifact.write",
        &format!("{label}/{}/{}", up.run_id, up.path),
        "ok",
    )
    .await?;
    uow.commit().await
}

/// The key a finished file lives at, rebuilt from its upload (`temp` is `mlflow/_uploads/<id>/<experiment>`).
fn target_key(up: &Upload) -> String {
    let experiment = up.temp.rsplit('/').next().unwrap_or_default();
    file_key(experiment, &up.run_id, &up.path)
}

/// Stores a file. The size must be said up front and must be what arrives.
///
/// # Errors
/// Not allowed, too large, a quota is full, or the body is not what was promised.
pub async fn put(
    app: &App,
    ctx: &WsCtx,
    path: &str,
    declared: Option<u64>,
    body: Body,
) -> Result<Value> {
    let at = address(ctx, path, false)?;
    let home = home(app, ctx, &at, Privilege::Modify).await?;
    let size = declared.ok_or_else(|| Error::Invalid("send the file's Content-Length".into()))?;
    if size > MAX_FILE {
        return Err(Error::TooLarge);
    }
    // A trace is read before it is kept: nothing that looks like a secret, and no content unless the experiment turned it on.
    let (size, body) = if home.is_trace() {
        if at.path != TRACE_FILE {
            return Err(missing());
        }
        if size > MAX_TRACE {
            return Err(Error::TooLarge);
        }
        let raw = axum::body::to_bytes(body, usize::try_from(MAX_TRACE).unwrap_or(usize::MAX))
            .await
            .map_err(|_| Error::Invalid("the trace is longer than it said".into()))?;
        if raw.len() as u64 != size {
            return Err(Error::Invalid(
                "the body is not as long as its Content-Length".into(),
            ));
        }
        let keep = super::traces::keeps_content(app, at.experiment).await?;
        let clean = super::guard::scrub(&raw, keep).map_err(|r| Error::Invalid(r.0.into()))?;
        (clean.len() as u64, Body::from(clean))
    } else {
        (size, body)
    };
    let id = new_id();
    let up = Upload {
        id: id.clone(),
        org_id: ctx.workspace.org_id.clone(),
        workspace_id: ctx.workspace.id.clone(),
        run_id: home.run.clone(),
        path: at.path.to_owned(),
        folder: home.folder.clone(),
        // The temporary key is outside every run's folder, and ends with the experiment so the target can be rebuilt after a crash.
        temp: format!("mlflow/_uploads/{id}/{}", home.experiment),
        bytes: i64::try_from(size).map_err(|_| Error::TooLarge)?,
        state: "reserved".into(),
        by_whom: ctx.identity.subject.clone(),
    };
    reserve(app, &up).await?;
    match stream_and_publish(app, &up, &home, size, body).await {
        Ok(()) => {
            let who = Who::of(&ctx.identity);
            complete(app, &up, &who, &home.label).await?;
            let _ = app.places.delete(&up.folder, &up.temp).await;
            Ok(json!({}))
        }
        Err(e) => {
            let _ = app.places.delete(&up.folder, &up.temp).await;
            let _ = store::delete_upload(app.db.pool(), &up.id).await;
            Err(e)
        }
    }
}

async fn stream_and_publish(
    app: &App,
    up: &Upload,
    home: &Home,
    size: u64,
    body: Body,
) -> Result<()> {
    let mut upload = app
        .places
        .begin_put(&up.folder, &up.temp, size)
        .await
        .map_err(file_error)?;
    let mut stream = body.into_data_stream();
    let mut got: u64 = 0;
    let deadline = Duration::from_millis(UPLOAD_LIFE_MS.unsigned_abs());
    let read = async {
        while let Some(chunk) = stream.next().await {
            let chunk =
                chunk.map_err(|e| Error::Invalid(format!("the upload was interrupted: {e}")))?;
            got += chunk.len() as u64;
            if got > size {
                return Err(Error::Invalid(
                    "the body is longer than its Content-Length".into(),
                ));
            }
            upload.write(&chunk).await?;
        }
        Ok::<(), Error>(())
    };
    tokio::time::timeout(deadline, read)
        .await
        .map_err(|_| Error::Invalid("the upload took too long".into()))??;
    if got != size {
        return Err(Error::Invalid(
            "the body is shorter than its Content-Length".into(),
        ));
    }
    upload.commit().await?;
    store::set_upload_state(
        app.db.pool(),
        &up.id,
        "publishing",
        now_ms() + UPLOAD_LIFE_MS,
    )
    .await?;
    app.places
        .publish(&up.folder, &up.temp, &home.key(&up.path))
        .await
        .map_err(file_error)
}

/// Removes a file, or everything below a folder.
///
/// # Errors
/// Not allowed, not there.
pub async fn delete(app: &App, ctx: &WsCtx, path: &str) -> Result<Value> {
    let at = address(ctx, path, false)?;
    let home = home(app, ctx, &at, Privilege::Modify).await?;
    if home.holder == Holder::Model {
        return Err(Error::Invalid(
            "a logged model's files are not deleted one by one: delete the model".into(),
        ));
    }
    let found =
        store::artifacts_under(app.db.pool(), &ctx.workspace.id, &home.run, at.path).await?;
    if found.is_empty() {
        return Err(missing());
    }
    for a in &found {
        match app.places.delete(&a.folder, &a.key).await {
            Ok(()) | Err(loamz_lake::files::FileError::NotFound) => {}
            Err(e) => return Err(file_error(e)),
        }
    }
    let mut uow = Uow::begin(app).await?;
    for a in &found {
        store::delete_artifact(&mut uow.tx, &ctx.workspace.id, &home.run, &a.path).await?;
    }
    uow.audit(
        &ctx.workspace.org_id,
        &Who::of(&ctx.identity),
        "mlflow.artifact.delete",
        &format!("{}/{}/{}", home.label, home.run, at.path),
        "ok",
    )
    .await?;
    uow.commit().await?;
    Ok(json!({}))
}

/// Finishes or removes the uploads whose time has passed. Safe to run again, and by several servers at once.
///
/// # Errors
/// The database could not be reached.
pub async fn sweep(app: &App) -> Result<usize> {
    let late = store::expired_uploads(app.db.pool(), now_ms()).await?;
    let mut handled = 0;
    for up in late {
        let still_there = app.places.open(&up.folder, &up.temp).await.is_ok();
        let target = target_key(&up);
        let finished = if up.state == "publishing" && still_there {
            // The copy may or may not have happened: do it again, it is the same bytes.
            app.places
                .publish(&up.folder, &up.temp, &target)
                .await
                .is_ok()
        } else {
            false
        };
        if finished {
            if complete(app, &up, &Who::system(&up.by_whom), "experiment")
                .await
                .is_err()
            {
                continue;
            }
        } else {
            store::delete_upload(app.db.pool(), &up.id).await?;
        }
        if still_there {
            let _ = app.places.delete(&up.folder, &up.temp).await;
        }
        handled += 1;
    }
    Ok(handled)
}

/// Runs [`sweep`] for as long as the server does.
pub async fn sweep_forever(app: Shared) {
    loop {
        if let Err(e) = sweep(&app).await {
            tracing::error!(error = %e, "the artifact sweep could not reach the database");
        }
        tokio::time::sleep(Duration::from_secs(30)).await;
    }
}

/// Takes away the files of runs that are being forgotten: the objects, then the rows.
///
/// # Errors
/// The storage could not be reached, or the database could not be written.
pub async fn forget_runs(app: &App, runs: &[String]) -> Result<()> {
    for run in runs {
        let mut held: Vec<Artifact> = store::artifacts_of_run(app.db.pool(), run).await?;
        for up in store::uploads_of_run(app.db.pool(), run).await? {
            held.push(Artifact {
                path: up.path.clone(),
                folder: up.folder.clone(),
                key: up.temp.clone(),
                bytes: 0,
            });
        }
        delete_objects(app, &held).await?;
        store::delete_artifacts_of_run(app.db.pool(), run).await?;
    }
    Ok(())
}

/// Takes away the stored bytes of files (a file already gone is not an error).
///
/// # Errors
/// The storage could not be reached.
pub(super) async fn delete_objects(app: &App, held: &[Artifact]) -> Result<()> {
    for a in held {
        match app.places.delete(&a.folder, &a.key).await {
            Ok(()) | Err(loamz_lake::files::FileError::NotFound) => {}
            Err(e) => return Err(e.into()),
        }
    }
    Ok(())
}
