//! Creating and changing pipelines, writing the file Airflow reads, and running a step as the pipeline's owner.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::{
    model::{
        Definition, Step, StepKind, airflow_file, dag_id, resolve_params, split_file, split_object,
        substitute, validate,
    },
    store,
};
use crate::{
    compute::{model::is_terminal, service as compute},
    governance::{
        audit::{model::Who, service::Uow},
        catalogs::{
            model::{Draft, Kind, Securable},
            service as catalogs,
        },
        context::WsCtx,
        iam::service as iam,
        orgs::service as orgs,
        workspaces::service as workspaces,
    },
    kernel::{
        auth::{Identity, Kind as IdentityKind, OrgRef},
        authz::Privilege,
        error::{Error, Result},
        state::App,
    },
};

/// Where the Airflow files go: one folder, the Dag folder of the one bundle Airflow reads.
fn folder(app: &App) -> Option<&Path> {
    app.airflow_dags_dir.as_deref()
}

/// Writes (or replaces) the file of one pipeline, whole or not at all, so Airflow never reads half of it.
fn write_file(dir: &Path, id: &str, definition: &Definition) -> Result<()> {
    let target: PathBuf = dir.join(format!("{}.yaml", dag_id(id)));
    let temporary = dir.join(format!(".{}.tmp", dag_id(id)));
    std::fs::create_dir_all(dir)
        .map_err(|e| Error::Unavailable(format!("the pipelines folder cannot be written: {e}")))?;
    std::fs::write(&temporary, airflow_file(id, definition))
        .map_err(|e| Error::Unavailable(format!("the pipeline file cannot be written: {e}")))?;
    std::fs::rename(&temporary, &target).map_err(|e| {
        Error::Unavailable(format!("the pipeline file cannot be put in place: {e}"))
    })?;
    Ok(())
}

/// Takes a pipeline's file away. Airflow then shows it as gone; its run history is removed with `forget`.
pub fn remove_file(app: &App, id: &str) {
    if let Some(dir) = folder(app) {
        let _ = std::fs::remove_file(dir.join(format!("{}.yaml", dag_id(id))));
    }
}

/// Writes every active pipeline's file again: after a start, a restore, or when the folder was lost. Safe to run any number of times.
///
/// # Errors
/// A pipeline that cannot be read or a folder that cannot be written.
pub async fn resync(app: &App) -> Result<usize> {
    let Some(dir) = folder(app) else { return Ok(0) };
    let all = store::all_active(app.db.pool()).await?;
    for (id, definition) in &all {
        write_file(dir, id, definition)?;
    }
    Ok(all.len())
}

/// Creates a validated pipeline and its catalog entry in one audited transaction, then its file.
///
/// # Errors
/// An invalid definition, no right to create here, or a name already taken.
pub async fn create(
    app: &App,
    ctx: &WsCtx,
    draft: Draft,
    definition: Definition,
) -> Result<Securable> {
    if draft.kind != Kind::Pipeline {
        return Err(Error::Invalid("expected a pipeline".into()));
    }
    validate(&definition).map_err(Error::Invalid)?;
    notifications(&ctx.workspace.id, &definition)?;
    let ingest_conns: Vec<String> = definition
        .steps
        .iter()
        .filter(|s| s.kind == StepKind::Ingest)
        .map(|s| s.connection.clone())
        .collect();
    if !ingest_conns.is_empty() {
        crate::compute::connections::service::require_connections(
            app,
            &ctx.identity,
            &ctx.workspace.id,
            ctx.org(),
            &ctx.sides,
            &ingest_conns,
        )
        .await?;
    }
    let description = definition.description.clone();
    let saved = definition.clone();
    let mut created = catalogs::create_with(
        app,
        &ctx.identity,
        &ctx.workspace.id,
        ctx.org(),
        &ctx.sides,
        draft,
        move |tx, entry| {
            Box::pin(async move {
                sqlx::query(
                    "UPDATE securables SET description = $2, description_folded = $3 WHERE id = $1",
                )
                .bind(&entry.id)
                .bind(&saved.description)
                .bind(saved.description.to_lowercase())
                .execute(&mut *tx)
                .await?;
                store::insert(tx, &entry.id, &saved).await
            })
        },
    )
    .await?;
    created.description = Some(description);
    if let Some(dir) = folder(app) {
        write_file(dir, &created.id, &definition)?;
    }
    Ok(created)
}

/// A pipeline's definition, for someone who may see it.
///
/// # Errors
/// Not found (also for what the caller may not see).
pub async fn get(app: &App, ctx: &WsCtx, id: &str) -> Result<(Securable, Definition)> {
    let (entry, target) = catalogs::target_in(app, &ctx.workspace.id, ctx.org(), id).await?;
    if entry.kind != Kind::Pipeline {
        return Err(Error::NotFound("not found".into()));
    }
    iam::require(
        app,
        &ctx.identity,
        ctx.org(),
        &ctx.sides,
        Privilege::Select,
        &target,
    )
    .await?;
    let (definition, _) = store::get(app.db.pool(), id)
        .await?
        .ok_or_else(|| Error::NotFound("not found".into()))?;
    Ok((entry, definition))
}

/// Who a pipeline tells of a failure: webhooks of its own workspace, and addresses that are addresses.
fn notifications(workspace: &str, definition: &Definition) -> Result<()> {
    use crate::{
        kernel::addresses::{valid_recipient, webhook_reference},
        work::NotifyConfig,
    };
    if let Some(reference) = &definition.webhook_ref {
        webhook_reference(workspace, reference)?;
    }
    match &definition.notify {
        Some(NotifyConfig::Webhook { reference }) => {
            webhook_reference(workspace, reference)?;
        }
        Some(NotifyConfig::Email { to }) if !to.iter().all(|a| valid_recipient(a)) => {
            return Err(Error::Invalid("a recipient is not an email address".into()));
        }
        _ => {}
    }
    Ok(())
}

/// Replaces a pipeline's definition (needs `MODIFY`) and its file.
///
/// # Errors
/// Not found, no right to change it, or an invalid definition.
pub async fn update(app: &App, ctx: &WsCtx, id: &str, definition: Definition) -> Result<Securable> {
    let (entry, target) = catalogs::target_in(app, &ctx.workspace.id, ctx.org(), id).await?;
    if entry.kind != Kind::Pipeline {
        return Err(Error::NotFound("not found".into()));
    }
    iam::require(
        app,
        &ctx.identity,
        ctx.org(),
        &ctx.sides,
        Privilege::Select,
        &target,
    )
    .await?;
    iam::require(
        app,
        &ctx.identity,
        ctx.org(),
        &ctx.sides,
        Privilege::Modify,
        &target,
    )
    .await?;
    validate(&definition).map_err(Error::Invalid)?;
    notifications(&ctx.workspace.id, &definition)?;
    let ingest_conns: Vec<String> = definition
        .steps
        .iter()
        .filter(|s| s.kind == StepKind::Ingest)
        .map(|s| s.connection.clone())
        .collect();
    if !ingest_conns.is_empty() {
        crate::compute::connections::service::require_connections(
            app,
            &ctx.identity,
            &ctx.workspace.id,
            ctx.org(),
            &ctx.sides,
            &ingest_conns,
        )
        .await?;
    }
    let mut uow = Uow::begin(app).await?;
    store::replace(&mut uow.tx, id, &definition).await?;
    sqlx::query("UPDATE securables SET description = $2, description_folded = $3 WHERE id = $1")
        .bind(id)
        .bind(&definition.description)
        .bind(definition.description.to_lowercase())
        .execute(&mut *uow.tx)
        .await?;
    uow.audit(
        ctx.org(),
        &Who::of(&ctx.identity),
        "pipeline.update",
        &format!("pipeline {id}"),
        "ok",
    )
    .await?;
    uow.commit().await?;
    if let Some(dir) = folder(app) {
        write_file(dir, id, &definition)?;
    }
    Ok(entry)
}

/// What a person may do with each pipeline of a workspace, for the token Airflow is given: the Dag ids they may see, run and change. Grants
/// are read again each time, so a lost right is lost here within a minute.
///
/// # Errors
/// A database failure.
pub async fn access(app: &App, ctx: &WsCtx) -> Result<Access> {
    let mut out = Access::default();
    for id in store::ids_in(app.db.pool(), &ctx.workspace.id).await? {
        let Ok((_, target)) = catalogs::target_in(app, &ctx.workspace.id, ctx.org(), &id).await
        else {
            continue;
        };
        let dag = dag_id(&id);
        if !iam::may(
            app,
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
        out.see.push(dag.clone());
        if iam::may(
            app,
            &ctx.identity,
            ctx.org(),
            &ctx.sides,
            Privilege::Execute,
            &target,
        )
        .await?
        {
            out.run.push(dag.clone());
        }
        if iam::may(
            app,
            &ctx.identity,
            ctx.org(),
            &ctx.sides,
            Privilege::Modify,
            &target,
        )
        .await?
        {
            out.edit.push(dag);
        }
    }
    Ok(out)
}

#[derive(Default, Debug)]
pub struct Access {
    pub see: Vec<String>,
    pub run: Vec<String>,
    pub edit: Vec<String>,
}

/// The pipeline owner's identity, as a schedule firing builds it: their rights now, not the rights they had when they made it.
async fn owner_context(app: &App, owner: &str, org: &str) -> Result<Identity> {
    let subject = owner
        .strip_prefix("user:")
        .ok_or_else(|| Error::Internal("a pipeline owner is not a person".into()))?;
    let groups = if let Some(directory) = &app.directory {
        directory.groups(subject).await?
    } else {
        Vec::new()
    };
    Ok(Identity {
        subject: subject.to_owned(),
        kind: IdentityKind::Person,
        client: "pipeline-worker".into(),
        name: subject.to_owned(),
        email: String::new(),
        groups,
        orgs: if org.starts_with("personal:") {
            vec![]
        } else {
            vec![OrgRef {
                id: org.to_owned(),
                alias: org.to_owned(),
            }]
        },
        roles: vec![],
        actor: None,
        scope: None,
        confined_to: None,
        only_catalogs: None,
    })
}

/// What Airflow is told after it asks for a step.
#[derive(Debug)]
pub struct Dispatched {
    pub run_id: String,
    pub state: String,
}

/// Runs one step of a pipeline as the pipeline's owner, with the owner's rights as they are now. Asked twice with the same `run_key`, it
/// answers with the run it made the first time.
///
/// # Errors
/// The pipeline or step is not there, the owner is gone or lost access (`Denied`, `NotFound`), or the step could not be queued.
pub async fn dispatch(
    app: &App,
    pipeline: &str,
    step_id: &str,
    run_key: &str,
    params: &serde_json::Map<String, Value>,
) -> Result<Dispatched> {
    let gone =
        |why: &'static str| move || Error::NotFound(format!("no such pipeline step ({why})"));
    if run_key.is_empty() || run_key.len() > 200 {
        return Err(Error::Invalid(
            "a step is asked for with a key of 1 to 200 characters".into(),
        ));
    }
    if let Some(run) = store::run_of_key(app.db.pool(), pipeline, run_key).await? {
        let run = crate::compute::store::run_by_id(app.db.pool(), &run)
            .await?
            .ok_or_else(gone("its run is gone"))?;
        return Ok(Dispatched {
            run_id: run.id,
            state: run.state,
        });
    }
    let place = store::place(app.db.pool(), pipeline)
        .await?
        .filter(|p| p.active)
        .ok_or_else(gone("no such pipeline"))?;
    let (definition, _) = store::get(app.db.pool(), pipeline)
        .await?
        .ok_or_else(gone("no definition"))?;
    let mut step = definition
        .steps
        .iter()
        .find(|s| s.id == step_id)
        .ok_or_else(gone("no such step"))?
        .clone();
    // The values are the ones the run was started with, checked again here against the definition: the operator's word is not taken.
    if !step.sql.is_empty() {
        let values = resolve_params(&definition, params).map_err(Error::Invalid)?;
        step.sql = substitute(&definition, &step.sql, &values).map_err(Error::Invalid)?;
    }
    if orgs::is_erasing(app, &place.org_id, &place.owner).await? {
        return Err(Error::Conflict("the pipeline owner is being erased".into()));
    }
    let identity = owner_context(app, &place.owner, &place.org_id).await?;
    let (workspace, standing) = workspaces::open(app, &identity, &place.workspace_id).await?;
    let sides = orgs::sides(app, &identity, &place.org_id).await?;
    let (entry, target) = catalogs::target_in(app, &workspace.id, &place.org_id, pipeline).await?;
    if entry.kind != Kind::Pipeline {
        return Err(gone("not a pipeline")());
    }
    iam::require(
        app,
        &identity,
        &place.org_id,
        &sides,
        Privilege::Execute,
        &target,
    )
    .await
    .map_err(hidden_access)?;
    let mut ctx = compute::Ctx {
        identity: &identity,
        workspace: &workspace,
        standing,
        sides: &sides,

        pipeline_run: None,
        function_call: None,
    };
    let folder = if step.kind == StepKind::IngestFiles {
        Some(
            new_files(app, &ctx, pipeline, &step)
                .await
                .map_err(hidden_access)?,
        )
    } else {
        None
    };
    let (volume, files) = folder.unwrap_or_default();
    ctx.pipeline_run = Some(compute::PipelineRun {
        pipeline,
        step: &step,
        key: run_key,
        files,
    });
    let result = if step.kind == StepKind::IngestFiles {
        compute::submit_folder_import(app, &ctx, &volume, &step).await
    } else {
        submit_step(app, &ctx, &place.name, &place.org_id, &step).await
    };
    let run = match result {
        Ok(run) => run,
        Err(err @ Error::Conflict(_)) => {
            let Some(id) = store::run_of_key(app.db.pool(), pipeline, run_key).await? else {
                return Err(err);
            };
            crate::compute::store::run_by_id(app.db.pool(), &id)
                .await?
                .ok_or_else(gone("its run is gone"))?
        }
        Err(err) => return Err(hidden_access(err)),
    };
    Ok(Dispatched {
        run_id: run.id,
        state: run.state,
    })
}

pub async fn evaluate_check(app: &App, run_id: &str) -> Result<()> {
    let Some(pending) = store::get_pending_check(app.db.pool(), run_id).await? else {
        return Ok(());
    };
    let Some(run) = crate::compute::store::run_by_id(app.db.pool(), run_id).await? else {
        return Ok(());
    };
    if !is_terminal(&run.state) {
        return Ok(());
    }
    let Some((definition, _)) = store::get(app.db.pool(), &pending.pipeline_id).await? else {
        return Ok(());
    };
    let Some(step) = definition.steps.iter().find(|s| s.id == pending.step) else {
        return Ok(());
    };
    let on_fail = step.on_fail.unwrap_or_default();

    let (passed, actual, err_msg) = if run.state != "succeeded" {
        (
            false,
            if run.error.is_empty() {
                format!("run {}", run.state)
            } else {
                run.error.clone()
            },
            format!("query {}", run.state),
        )
    } else if let Some(expect) = &step.expect {
        if let Ok(res_val) = serde_json::from_str::<Value>(&run.result) {
            let cols: Vec<String> = res_val["columns"]
                .as_array()
                .map(|arr| {
                    arr.iter()
                        .filter_map(|c| c["name"].as_str().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default();
            let rows: Vec<Vec<Value>> = res_val["rows"]
                .as_array()
                .map(|arr| arr.iter().filter_map(|r| r.as_array().cloned()).collect())
                .unwrap_or_default();
            let (p, actual) = expect.evaluate(&cols, &rows);
            let msg = if p {
                String::new()
            } else {
                format!(
                    "quality check '{}' failed: expected {} {} {}, got {}",
                    step.id,
                    expect.column,
                    expect.op.as_str(),
                    expect.value,
                    actual
                )
            };
            (p, actual, msg)
        } else {
            (
                false,
                "invalid result format".to_owned(),
                "invalid result format".to_owned(),
            )
        }
    } else {
        (true, String::new(), String::new())
    };

    let mut conn = app.db.pool().acquire().await?;
    store::finish_pending_check(
        &mut conn,
        run_id,
        &pending.pipeline_id,
        &pending.step,
        &pending.run_key,
        passed,
        &actual,
    )
    .await?;

    if !passed && on_fail == super::model::OnFail::Fail {
        sqlx::query("UPDATE runs SET state = 'failed', error = $2 WHERE id = $1")
            .bind(run_id)
            .bind(&err_msg)
            .execute(&mut *conn)
            .await?;
        app.finished.notify_waiters();
    }
    Ok(())
}

fn hidden_access(error: Error) -> Error {
    if matches!(error, Error::Denied(_)) {
        Error::NotFound("no such pipeline step or input".into())
    } else {
        error
    }
}

async fn resolve_step_object(
    app: &App,
    ctx: &compute::Ctx<'_>,
    name: &str,
) -> Result<(Securable, crate::kernel::authz::Target)> {
    let org = &ctx.workspace.org_id;
    if let Some(parts) = split_object(name) {
        return catalogs::resolve(app, &ctx.workspace.id, org, &parts).await;
    }
    catalogs::target_in(app, &ctx.workspace.id, org, name).await
}

async fn new_files(
    app: &App,
    ctx: &compute::Ctx<'_>,
    pipeline: &str,
    step: &Step,
) -> Result<(String, Vec<(String, i64)>)> {
    let (volume, target) = resolve_step_object(app, ctx, &step.volume).await?;
    if volume.kind != Kind::Volume {
        return Err(Error::NotFound("no such volume".into()));
    }
    iam::require(
        app,
        ctx.identity,
        &ctx.workspace.org_id,
        ctx.sides,
        Privilege::ReadVolume,
        &target,
    )
    .await?;
    let seen = store::seen_files(app.db.pool(), pipeline, &step.id).await?;
    let prefix = if step.folder.is_empty() {
        String::new()
    } else {
        format!("{}/", step.folder)
    };
    let suffix = format!(".{}", step.format);
    let mut files = app.places.list(&volume.folder).await?;
    files.sort_by(|a, b| a.path.cmp(&b.path));
    let new = files
        .into_iter()
        .filter(|f| f.path.starts_with(&prefix) && f.path.to_ascii_lowercase().ends_with(&suffix))
        .map(|f| (f.path, i64::try_from(f.size).unwrap_or(i64::MAX)))
        .filter(|file| !seen.contains(file))
        .take(step.max_files.unwrap_or(1))
        .collect();
    Ok((volume.id, new))
}

/// Makes the run one step asks for, through the same submission paths as a person's own request.
async fn submit_step(
    app: &App,
    ctx: &compute::Ctx<'_>,
    pipeline_name: &str,
    org: &str,
    step: &Step,
) -> Result<crate::compute::model::Run> {
    let workspace = ctx.workspace;
    let title = format!("{pipeline_name} · {}", step.id);
    Ok(match step.kind {
        StepKind::Sql | StepKind::Check => {
            let request = compute::SqlRequest {
                sql: step.sql.clone(),
                limit: None,
                target: None,
                export: false,
                save: None,
                idempotency_key: None,
            };
            compute::submit_sql(app, ctx, request).await?
        }
        StepKind::Job => {
            let (file, path) = split_file(&step.file)
                .ok_or_else(|| Error::Invalid("a step names its file wrongly".into()))?;
            let (volume, _) = catalogs::resolve(app, &workspace.id, org, &file).await?;
            let named = |name: &str| {
                split_object(name)
                    .ok_or_else(|| Error::Invalid("a step names an input or output wrongly".into()))
            };
            let output = if step.output.is_empty() {
                String::new()
            } else {
                catalogs::resolve(app, &workspace.id, org, &named(&step.output)?)
                    .await?
                    .0
                    .id
            };
            let mut inputs = Vec::new();
            for input in &step.inputs {
                let (found, _) = catalogs::resolve(app, &workspace.id, org, &named(input)?).await?;
                inputs.push(found.id);
            }
            let request: compute::JobRequest = serde_json::from_value(json!({
                "title": title, "file": {"volume": volume.id, "path": path}, "output": output,
                "inputs": inputs, "table_writes": step.table_writes, "timeout_s": step.timeout_s.unwrap_or(3600),
                "secrets": step.secrets, "connections": step.connections
            }))
            .map_err(|_| Error::Internal("a pipeline job could not be made".into()))?;
            compute::submit_job(app, ctx, request).await?
        }
        StepKind::Import => {
            let (file, path) = split_file(&step.file)
                .ok_or_else(|| Error::Invalid("a step names its file wrongly".into()))?;
            let (volume, _) = catalogs::resolve(app, &workspace.id, org, &file).await?;
            let request = compute::ImportRequest {
                target: step.target.clone(),
                volume: volume.id,
                path,
                url: String::new(),
                format: String::new(),
                mode: if step.mode.is_empty() {
                    "create".into()
                } else {
                    step.mode.clone()
                },
                target_compute: None,
            };
            compute::submit_import(app, ctx, request).await?
        }
        StepKind::Maintenance => {
            let (table, _) = resolve_step_object(app, ctx, &step.table).await?;
            compute::submit_maintenance(app, ctx, &table.id, &step.action, step.older_than).await?
        }
        StepKind::IngestFiles => {
            return Err(Error::Internal("folder import was not prepared".into()));
        }
        StepKind::Ingest => {
            let request = crate::compute::connections::model::IngestRequest {
                connection: step.connection.clone(),
                source: crate::compute::connections::model::IngestSource {
                    tables: step.tables.clone(),
                    query: (!step.sql.trim().is_empty()).then(|| step.sql.clone()),
                },
                target: step.target.clone(),
                mode: if step.mode.is_empty() {
                    "replace".into()
                } else {
                    step.mode.clone()
                },
                key: step.key.clone(),
                target_compute: None,
            };
            crate::compute::connections::service::submit_ingest(app, ctx, request).await?
        }
    })
}

/// How a run a step made is doing: only such runs can be asked about.
///
/// # Errors
/// Not a step's run.
pub async fn status(app: &App, run_id: &str) -> Result<Value> {
    let gone = || Error::NotFound("no such step run".into());
    let pipeline = store::pipeline_of_run(app.db.pool(), run_id)
        .await?
        .ok_or_else(gone)?;
    let mut run = crate::compute::store::run_by_id(app.db.pool(), run_id)
        .await?
        .ok_or_else(gone)?;
    if is_terminal(&run.state) {
        evaluate_check(app, run_id).await?;
        if let Some(reloaded) = crate::compute::store::run_by_id(app.db.pool(), run_id).await? {
            run = reloaded;
        }
        if run.state == "failed" {
            let _ = alert_failed_run(app, &pipeline, &run).await;
        }
    }
    Ok(
        json!({"run_id": run.id, "state": run.state, "finished": is_terminal(&run.state), "error": run.error, "exit_code": run.exit_code}),
    )
}

/// Triggers an alert when a pipeline run has failed, if notification is configured.
pub async fn alert_failed_run(
    app: &App,
    pipeline_id: &str,
    run: &crate::compute::model::Run,
) -> Result<bool> {
    if run.state != "failed" {
        return Ok(false);
    }
    let Some((definition, _)) = store::get(app.db.pool(), pipeline_id).await? else {
        return Ok(false);
    };
    let notify_config = if let Some(n) = &definition.notify {
        Some(n.clone())
    } else {
        definition
            .webhook_ref
            .as_ref()
            .map(|w| crate::work::NotifyConfig::Webhook {
                reference: w.clone(),
            })
    };
    let Some(notify) = notify_config else {
        return Ok(false);
    };

    let now = crate::kernel::now_ms();
    let res = sqlx::query(
        "INSERT INTO pipeline_failed_alerts (run_id, pipeline_id, notified_ms) VALUES ($1, $2, $3)",
    )
    .bind(&run.id)
    .bind(pipeline_id)
    .bind(now)
    .execute(app.db.pool())
    .await;
    if res.is_err() {
        return Ok(false);
    }

    let payload = json!({
        "id": crate::kernel::new_id(),
        "pipeline_id": pipeline_id,
        "run_id": run.id,
        "state": "failed",
        "error": run.error,
        "created_ms": now,
    });

    let sent = crate::work::send_alert(app, &run.workspace_id, &notify, &payload).await;
    if let Err(e) = sent {
        tracing::warn!(pipeline_id, run_id = %run.id, error = %e, "could not deliver pipeline failure alert");
        return Err(e);
    }
    Ok(true)
}

fn http_client() -> &'static reqwest::Client {
    static CLIENT: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap_or_default()
    })
}

/// Takes away what Airflow holds for a pipeline that has been deleted or dropped:
/// its DAG and run history. Safe to run again (what is already gone is not an error).
pub async fn forget_airflow(app: &App, id: &str) -> Result<()> {
    let Some(base_url) = app.airflow_url.as_deref() else {
        return Ok(());
    };
    let dag = dag_id(id);
    let Ok(token) = super::token::system_token(app, &dag) else {
        return Ok(());
    };
    let base = base_url.trim_end_matches('/');

    let url = format!("{base}/api/v2/dags/{dag}");
    let resp = http_client().delete(&url).bearer_auth(&token).send().await;

    match resp {
        Ok(reply) => {
            let status = reply.status();
            if status.is_success() || status == reqwest::StatusCode::NOT_FOUND {
                tracing::info!(pipeline_id = id, dag = %dag, "Airflow DAG and history deleted");
                return Ok(());
            }
            tracing::warn!(status = %status, dag = %dag, "Airflow DELETE dags non-success; attempting dagRuns cleanup");
            if let Ok(runs_resp) = http_client()
                .get(format!("{base}/api/v2/dags/{dag}/dagRuns"))
                .bearer_auth(&token)
                .send()
                .await
                && let Ok(runs_json) = runs_resp.json::<Value>().await
                && let Some(dag_runs) = runs_json["dag_runs"].as_array()
            {
                for run in dag_runs {
                    if let Some(run_id) = run["dag_run_id"].as_str() {
                        let _ = http_client()
                            .delete(format!("{base}/api/v2/dags/{dag}/dagRuns/{run_id}"))
                            .bearer_auth(&token)
                            .send()
                            .await;
                    }
                }
                let _ = http_client().delete(&url).bearer_auth(&token).send().await;
            }
            Ok(())
        }
        Err(e) => {
            tracing::warn!(error = %e, dag = %dag, "could not reach Airflow to delete DAG history");
            Ok(())
        }
    }
}

/// Takes away what Airflow and the file system hold for a pipeline that has been deleted or dropped:
/// removes its file and erases its DAG run history. Safe to run any number of times.
pub async fn forget(app: &App, id: &str) -> Result<()> {
    remove_file(app, id);
    forget_airflow(app, id).await?;
    Ok(())
}

/// Deletes a pipeline, cleans up its Airflow file and run history, and removes its catalog entry in one audited Uow.
pub async fn delete(app: &App, ctx: &WsCtx, id: &str) -> Result<()> {
    let (entry, target) = catalogs::target_in(app, &ctx.workspace.id, ctx.org(), id).await?;
    if entry.kind != Kind::Pipeline {
        return Err(Error::NotFound("not found".into()));
    }
    iam::require(
        app,
        &ctx.identity,
        ctx.org(),
        &ctx.sides,
        Privilege::Select,
        &target,
    )
    .await?;
    let can_delete = iam::may(
        app,
        &ctx.identity,
        ctx.org(),
        &ctx.sides,
        Privilege::Manage,
        &target,
    )
    .await?
        || iam::may(
            app,
            &ctx.identity,
            ctx.org(),
            &ctx.sides,
            Privilege::Modify,
            &target,
        )
        .await?;
    if !can_delete {
        return Err(Error::NotFound("not found".into()));
    }

    forget(app, id).await?;

    let mut uow = Uow::begin(app).await?;
    iam::forget_securable(&mut uow, ctx.org(), id).await?;
    catalogs::remove_row(&mut uow, ctx.org(), id).await?;
    uow.audit(
        ctx.org(),
        &Who::of(&ctx.identity),
        "pipeline.delete",
        &format!("pipeline {id}"),
        "ok",
    )
    .await?;
    uow.commit().await?;
    Ok(())
}

/// The steps of a pipeline, for a console that shows them without the statements.
#[must_use]
pub fn outline(definition: &Definition) -> Vec<Value> {
    definition
        .steps
        .iter()
        .map(|s: &Step| json!({"id": s.id, "kind": s.kind, "needs": s.needs}))
        .collect()
}
