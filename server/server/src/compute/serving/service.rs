//! Catalog permissions, endpoint lifecycle and authorization of leased serve runs.

use super::{
    model::{Definition, Resolved, ServeSpec, State, validate},
    store,
};
use crate::{
    compute::{
        model::{Limits, Run, Target},
        service::{self as compute, Ctx},
    },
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
        now_ms,
        state::App,
    },
};

pub async fn create(
    app: &App,
    ctx: &WsCtx,
    draft: Draft,
    definition: Definition,
) -> Result<Securable> {
    if ctx.identity.kind != IdentityKind::Person || ctx.identity.actor.is_some() {
        return Err(Error::NotFound("not found".into()));
    }
    validate(&definition).map_err(|e| Error::Invalid(e.into()))?;
    catalogs::create_with(
        app,
        &ctx.identity,
        &ctx.workspace.id,
        ctx.org(),
        &ctx.sides,
        draft,
        move |tx, entry| Box::pin(async move { store::insert(tx, &entry.id, &definition).await }),
    )
    .await
}

pub(super) async fn endpoint(
    app: &App,
    ctx: &WsCtx,
    id: &str,
    privilege: Privilege,
) -> Result<Securable> {
    let (entry, target) = catalogs::target_in(app, &ctx.workspace.id, ctx.org(), id).await?;
    if entry.kind != Kind::Endpoint {
        return Err(Error::NotFound("not found".into()));
    }
    iam::require(
        app,
        &ctx.identity,
        ctx.org(),
        &ctx.sides,
        privilege,
        &target,
    )
    .await
    .map_err(|error| match error {
        Error::Denied(_) => Error::NotFound("not found".into()),
        other => other,
    })?;
    Ok(entry)
}

#[derive(serde::Serialize, utoipa::ToSchema)]
pub struct ServingEndpoint {
    id: String,
    name: String,
    parent_id: String,
    definition: Definition,
    model: String,
    #[schema(required = true)]
    version: Option<String>,
    #[schema(required = true)]
    served_version: Option<String>,
    #[schema(required = true)]
    compute: Option<String>,
    state: State,
    replicas: i32,
    #[schema(required = true)]
    error: Option<&'static str>,
    #[schema(required = true)]
    last_request_ms: Option<i64>,
    requests_24h: i64,
    errors_24h: i64,
    #[schema(required = true)]
    p50_ms: Option<i64>,
    #[schema(required = true)]
    p95_ms: Option<i64>,
}

#[derive(serde::Serialize, utoipa::ToSchema)]
pub struct ServingPower {
    id: String,
    state: State,
}

pub async fn get(app: &App, ctx: &WsCtx, id: &str) -> Result<ServingEndpoint> {
    let entry = endpoint(app, ctx, id, Privilege::Select).await?;
    status(app, &entry).await
}

async fn status(app: &App, entry: &Securable) -> Result<ServingEndpoint> {
    let def = store::get(app.db.pool(), &entry.id).await?;
    let runtime = store::runtime(app.db.pool(), &entry.id).await?;
    let state = runtime.state();
    let usage = store::calls::stats(app.db.pool(), &entry.id, now_ms()).await?;
    let name = catalogs::display_path(app, &entry.org_id, entry).await?;
    // The version the current run loaded: an alias is a version once its run has asked for the files.
    let served = if runtime.active() {
        store::spec_of(app.db.pool(), &runtime.run_id)
            .await?
            .and_then(|spec| serde_json::from_str::<ServeSpec>(&spec).ok())
            .and_then(|spec| spec.resolved)
    } else {
        None
    };
    Ok(ServingEndpoint {
        id: entry.id.clone(),
        name,
        parent_id: entry.parent_id.clone(),
        model: def.model.clone(),
        version: def.version.as_ref().or(def.alias.as_ref()).cloned(),
        served_version: served.map(|r| r.version),
        compute: def.compute.clone(),
        definition: def,
        state,
        replicas: i32::from(state == State::Ready),
        error: (state == State::Failed).then_some("the serving run ended before it was stopped"),
        last_request_ms: usage.last_request_ms,
        requests_24h: usage.requests_24h,
        errors_24h: usage.errors_24h,
        p50_ms: usage.p50_ms,
        p95_ms: usage.p95_ms,
    })
}

pub async fn logs(app: &App, ctx: &WsCtx, id: &str, tail: usize) -> Result<Vec<String>> {
    let hidden = || Error::NotFound("not found".into());
    let entry = endpoint(app, ctx, id, Privilege::Select).await?;
    if ctx.identity.kind != IdentityKind::Person
        || ctx.identity.actor.is_some()
        || entry.owner.strip_prefix("user:") != Some(&ctx.identity.subject)
    {
        return Err(hidden());
    }
    let Some((spec, stdout)) = store::stdout(app.db.pool(), id, &ctx.workspace.id).await? else {
        return Ok(Vec::new());
    };
    let spec: ServeSpec = serde_json::from_str(&spec)
        .map_err(|_| Error::Internal("invalid serving run specification".into()))?;
    if spec.owner != entry.owner || spec.endpoint_id != id {
        return Err(hidden());
    }
    let model = model_for(
        app,
        &ctx.identity,
        &ctx.workspace.id,
        ctx.org(),
        &spec.definition.model,
    )
    .await?;
    if model.id != spec.model_id {
        return Err(hidden());
    }
    let mut lines: Vec<_> = stdout
        .lines()
        .rev()
        .take(tail.min(200))
        .map(str::to_owned)
        .collect();
    lines.reverse();
    Ok(lines)
}

pub async fn list(app: &App, ctx: &WsCtx) -> Result<Vec<ServingEndpoint>> {
    let mut entries = Vec::new();
    for id in store::ids(app.db.pool(), &ctx.workspace.id).await? {
        let (entry, target) =
            match catalogs::target_in(app, &ctx.workspace.id, ctx.org(), &id).await {
                Ok(value) => value,
                Err(Error::NotFound(_)) => continue,
                Err(other) => return Err(other),
            };
        if iam::may(
            app,
            &ctx.identity,
            ctx.org(),
            &ctx.sides,
            Privilege::Select,
            &target,
        )
        .await?
        {
            match status(app, &entry).await {
                Ok(item) => entries.push(item),
                Err(Error::NotFound(_)) => {}
                Err(other) => return Err(other),
            }
        }
    }
    Ok(entries)
}

pub async fn update(app: &App, ctx: &WsCtx, id: &str, definition: Definition) -> Result<()> {
    let entry = endpoint(app, ctx, id, Privilege::Modify).await?;
    validate(&definition).map_err(|e| Error::Invalid(e.into()))?;
    let mut uow = Uow::begin(app).await?;
    uow.audit(
        ctx.org(),
        &Who::of(&ctx.identity),
        "serving.update",
        &format!("endpoint {}", entry.id),
        "ok",
    )
    .await?;
    store::lock(&mut uow.tx, id).await?;
    if store::runtime(&mut *uow.tx, id).await?.active() {
        return Err(Error::Conflict(
            "stop the endpoint before changing its definition".into(),
        ));
    }
    let old = store::get(&mut *uow.tx, id).await?;
    if (old.model != definition.model
        || old.version != definition.version
        || old.alias != definition.alias
        || old.env != definition.env
        || old.feature_views != definition.feature_views)
        && (ctx.identity.kind != IdentityKind::Person
            || ctx.identity.actor.is_some()
            || entry.owner.strip_prefix("user:") != Some(&ctx.identity.subject))
    {
        return Err(Error::NotFound("not found".into()));
    }
    store::replace(&mut uow.tx, id, &definition).await?;
    uow.commit().await
}

/// Serving loads the model under the current rights of the endpoint owner.
async fn owner_identity(app: &App, owner: &str, org: &str) -> Result<Identity> {
    let subject = owner
        .strip_prefix("user:")
        .ok_or_else(|| Error::NotFound("endpoint owner not found".into()))?;
    if orgs::is_erasing(app, org, owner).await? {
        return Err(Error::NotFound("endpoint owner not found".into()));
    }
    let groups = if let Some(directory) = &app.directory {
        directory.groups(subject).await?
    } else {
        Vec::new()
    };
    Ok(Identity {
        subject: subject.to_owned(),
        kind: IdentityKind::Person,
        client: "serving-worker".into(),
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

async fn model_for(
    app: &App,
    owner: &Identity,
    workspace: &str,
    org: &str,
    name: &str,
) -> Result<Securable> {
    let (workspace, standing) = workspaces::open(app, owner, workspace).await?;
    if workspace.org_id != org
        || !workspaces::entitled(app, owner, &workspace.id, standing, "compute-create").await?
    {
        return Err(Error::NotFound("endpoint owner cannot run compute".into()));
    }
    let path: Vec<_> = name.split('.').map(str::to_owned).collect();
    let (model, target) = catalogs::resolve(app, &workspace.id, org, &path).await?;
    let sides = orgs::sides(app, owner, org).await?;
    if model.kind != Kind::Model
        || model.classification != "normal"
        || !iam::may(app, owner, org, &sides, Privilege::Select, &target).await?
    {
        return Err(Error::NotFound("model not found".into()));
    }
    Ok(model)
}

/// The feature views an endpoint names, as its owner may read them now: one that is gone or not theirs to read stops the start.
async fn views_of(
    app: &App,
    owner: &Identity,
    workspace: &str,
    org: &str,
    definition: &Definition,
) -> Result<Vec<String>> {
    let hidden = || Error::NotFound("feature view not found".into());
    let sides = orgs::sides(app, owner, org).await?;
    let mut ids = Vec::with_capacity(definition.feature_views.len());
    for name in &definition.feature_views {
        let path: Vec<_> = name.split('.').map(str::to_owned).collect();
        let (view, target) = catalogs::resolve(app, workspace, org, &path)
            .await
            .map_err(|_| hidden())?;
        if view.kind != Kind::FeatureView
            || !iam::may(app, owner, org, &sides, Privilege::Select, &target).await?
        {
            return Err(hidden());
        }
        ids.push(view.id);
    }
    Ok(ids)
}

fn compute_context(ctx: &WsCtx) -> Ctx<'_> {
    Ctx {
        identity: &ctx.identity,
        workspace: &ctx.workspace,
        standing: ctx.standing,
        sides: &ctx.sides,

        pipeline_run: None,
        function_call: None,
    }
}

pub async fn start(app: &App, ctx: &WsCtx, id: &str) -> Result<ServingPower> {
    let entry = endpoint(app, ctx, id, Privilege::Modify).await?;
    let current = store::runtime(app.db.pool(), id).await?;
    if current.active() {
        if current.cancel {
            return Err(Error::Conflict("the previous run is still stopping".into()));
        }
        return power_state(app, id).await;
    }
    queue_run(app, ctx, &entry).await?;
    power_state(app, id).await
}

pub(super) async fn queue_run(app: &App, ctx: &WsCtx, entry: &Securable) -> Result<()> {
    let definition = store::get(app.db.pool(), &entry.id).await?;
    let owner = owner_identity(app, &entry.owner, ctx.org()).await?;
    let model = model_for(app, &owner, &ctx.workspace.id, ctx.org(), &definition.model).await?;
    let feature_view_ids = views_of(app, &owner, &ctx.workspace.id, ctx.org(), &definition).await?;
    let spec = ServeSpec {
        endpoint_id: entry.id.clone(),
        owner: entry.owner.clone(),
        model_id: model.id,
        feature_view_ids,
        definition,
        resolved: None,
    };
    compute::submit_serve(app, &compute_context(ctx), &owner, &spec, &entry.name).await
}

async fn power_state(app: &App, id: &str) -> Result<ServingPower> {
    let runtime = store::runtime(app.db.pool(), id).await?;
    Ok(ServingPower {
        id: id.to_owned(),
        state: runtime.state(),
    })
}

/// Called by the shared run queue inside the same transaction as admission and its audit.
pub(in crate::compute) async fn attach(conn: &mut sqlx::AnyConnection, run: &Run) -> Result<()> {
    let spec = decode(run)?;
    store::attach(conn, &spec, &run.id).await?;
    crate::governance::lineage::service::serving(
        conn,
        &run.workspace_id,
        &spec.feature_view_ids,
        &spec.endpoint_id,
        &run.title,
        &run.id,
    )
    .await
}

pub(super) fn decode(run: &Run) -> Result<ServeSpec> {
    serde_json::from_str(&run.spec)
        .map_err(|_| Error::Internal("invalid serving run specification".into()))
}

pub async fn stop(app: &App, ctx: &WsCtx, id: &str) -> Result<ServingPower> {
    let entry = endpoint(app, ctx, id, Privilege::Modify).await?;
    stop_run(
        app,
        &entry.org_id,
        id,
        &Who::of(&ctx.identity),
        Stop::Requested,
    )
    .await?;
    power_state(app, id).await
}

enum Stop<'a> {
    Requested,
    Idle { run: &'a str, now: i64 },
    Revoked { run: &'a str },
}

async fn stop_run(app: &App, org: &str, id: &str, who: &Who, reason: Stop<'_>) -> Result<()> {
    let outcome = match reason {
        Stop::Requested => "ok",
        Stop::Idle { .. } => "idle",
        Stop::Revoked { .. } => "access lost",
    };
    let mut uow = Uow::begin(app).await?;
    if let Stop::Idle { run, now } = reason {
        if !store::relay::lock_run(&mut uow.tx, run, now_ms(), false).await?
            || store::relay::pending(&mut *uow.tx, run, now_ms()).await?
        {
            return Ok(());
        }
        // Recheck the current activity under the run lock used by relay admission.
        if !store::relay::due(&mut *uow.tx, id, run, now).await? {
            return Ok(());
        }
    }
    let runtime = store::runtime(&mut *uow.tx, id).await?;
    let should_stop = match reason {
        Stop::Requested => runtime.active() && !runtime.cancel,
        Stop::Idle { run, now } => {
            runtime.run_id == run
                && runtime.state() == State::Ready
                && runtime.idle_ms > 0
                && runtime.activity_ms + runtime.idle_ms <= now
        }
        Stop::Revoked { run } => runtime.run_id == run && runtime.active() && !runtime.cancel,
    };
    let failed = matches!(reason, Stop::Requested) && runtime.state() == State::Failed;
    let target = format!("endpoint {id}");
    if failed {
        // Clearing a terminal pointer only touches the endpoint row. Serialize with a new start.
        uow.audit(org, who, "serving.stop", &target, outcome)
            .await?;
        if !store::clear_run(&mut uow.tx, id, &runtime.run_id).await? {
            return Ok(());
        }
    } else if should_stop && store::cancel(&mut uow.tx, &runtime.run_id, now_ms()).await? {
        uow.audit(org, who, "serving.stop", &target, outcome)
            .await?;
    } else {
        return Ok(());
    }
    uow.commit().await?;
    app.finished.notify_waiters();
    Ok(())
}

pub async fn stop_idle(app: &App, now: i64) -> Result<()> {
    store::calls::expire(app.db.pool(), now).await?;
    store::relay::sweep(app.db.pool(), now).await?;
    for (endpoint, org, run) in store::idle(app.db.pool(), now).await? {
        match stop_run(
            app,
            &org,
            &endpoint,
            &Who::system(""),
            Stop::Idle { run: &run, now },
        )
        .await
        {
            Ok(()) | Err(Error::NotFound(_) | Error::Unavailable(_)) => {}
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

pub(in crate::compute) async fn authorize_run(
    app: &App,
    target: &Target,
    run: &Run,
) -> Result<Limits> {
    let spec = decode(run)?;
    let hidden = || Error::NotFound("no such serving run".into());
    if run.target_id != target.id || run.workspace_id != target.workspace_id || target.serverless()
    {
        return Err(hidden());
    }
    orgs::require_active(app, &run.org_id).await?;
    let (entry, _) =
        catalogs::target_in(app, &run.workspace_id, &run.org_id, &spec.endpoint_id).await?;
    let current = store::runtime(app.db.pool(), &entry.id).await?;
    if entry.kind != Kind::Endpoint
        || entry.owner != spec.owner
        || current.run_id != run.id
        || current.cancel
    {
        return Err(hidden());
    }
    let owner = owner_identity(app, &spec.owner, &run.org_id).await?;
    let model = model_for(
        app,
        &owner,
        &run.workspace_id,
        &run.org_id,
        &spec.definition.model,
    )
    .await?;
    let allowed = catalogs::compute_policy_of(app, &run.org_id, &model.id).await?;
    if model.id != spec.model_id || (!allowed.is_empty() && !allowed.contains(&target.id)) {
        return Err(hidden());
    }
    Ok(Limits {
        memory_mb: spec.definition.memory_mb,
        cpu_millis: spec.definition.cpu_millis,
        timeout_s: 0,
    })
}

/// A heartbeat may mark the worker ready once its local scoring process answers.
pub(in crate::compute) async fn heartbeat(
    app: &App,
    target: &Target,
    run: &Run,
    ready: bool,
) -> Result<bool> {
    let spec = decode(run)?;
    if authorize_run(app, target, run).await.is_err() {
        match stop_run(
            app,
            &run.org_id,
            &spec.endpoint_id,
            &Who::system(""),
            Stop::Revoked { run: &run.id },
        )
        .await
        {
            Ok(()) | Err(Error::NotFound(_) | Error::Unavailable(_)) => return Ok(true),
            Err(error) => return Err(error),
        }
    }
    if ready {
        let current = store::runtime(app.db.pool(), &spec.endpoint_id).await?;
        if current.activity_ms == 0 {
            let mut uow = Uow::begin(app).await?;
            uow.audit(
                &run.org_id,
                &Who::system(""),
                "serving.ready",
                &format!("endpoint {}", spec.endpoint_id),
                "ok",
            )
            .await?;
            if store::mark_ready(&mut uow.tx, &spec.endpoint_id, &run.id, now_ms()).await? {
                uow.commit().await?;
            }
        }
    }
    Ok(false)
}

/// A live serve run of this agent, as the model's files are asked for: what the run is for, and the version it fixed, if it has.
pub struct Lease {
    pub run_id: String,
    pub org_id: String,
    pub workspace_id: String,
    pub endpoint_id: String,
    /// The registered model, `catalog.schema.name`, and the version or alias the endpoint names.
    pub model: String,
    pub version: Option<String>,
    pub alias: Option<String>,
    pub resolved: Option<Resolved>,
    /// What the saved specification was when it was read (so [`fix`] can tell it has not changed).
    spec: String,
}

/// The run an agent asks for the model's files of: its own, leased, not ended, and the owner may still read the model (as at heartbeat).
/// Anything else is not there.
///
/// # Errors
/// Not found, or the database could not be read.
pub async fn lease(app: &App, target: &Target, run_id: &str) -> Result<Lease> {
    let run = compute::serving_run(app, target, run_id).await?;
    authorize_run(app, target, &run)
        .await
        .map_err(|error| match error {
            Error::Denied(_) => Error::NotFound("no such serving run".into()),
            other => other,
        })?;
    let spec = decode(&run)?;
    Ok(Lease {
        run_id: run.id,
        org_id: run.org_id,
        workspace_id: run.workspace_id,
        endpoint_id: spec.endpoint_id,
        model: spec.definition.model,
        version: spec.definition.version,
        alias: spec.definition.alias,
        resolved: spec.resolved,
        spec: run.spec,
    })
}

/// Fixes the version a run loads, once. If another call fixed it first, that one stands and is returned.
///
/// # Errors
/// The run is gone, or the database could not be written.
pub async fn fix(app: &App, lease: &Lease, resolved: Resolved) -> Result<Resolved> {
    let mut spec: ServeSpec = serde_json::from_str(&lease.spec)
        .map_err(|_| Error::Internal("invalid serving run specification".into()))?;
    spec.resolved = Some(resolved.clone());
    let new = serde_json::to_string(&spec)
        .map_err(|_| Error::Internal("could not encode serving run".into()))?;
    let mut uow = Uow::begin(app).await?;
    uow.audit(
        &lease.org_id,
        &Who::system(""),
        "serving.version",
        &format!(
            "endpoint {} run {} version {}",
            lease.endpoint_id, lease.run_id, resolved.version
        ),
        "ok",
    )
    .await?;
    if store::replace_spec(&mut uow.tx, &lease.run_id, &lease.spec, &new).await? {
        uow.commit().await?;
        return Ok(resolved);
    }
    drop(uow);
    let current = store::spec_of(app.db.pool(), &lease.run_id)
        .await?
        .and_then(|saved| serde_json::from_str::<ServeSpec>(&saved).ok())
        .and_then(|saved| saved.resolved);
    current.ok_or_else(|| Error::NotFound("no such serving run".into()))
}
