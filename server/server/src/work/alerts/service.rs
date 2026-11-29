//! Alerts service: creation, update, lifecycle, evaluation, history and notifications.

use std::time::Duration;

use super::{
    model::{
        Alert, AlertHistoryItem, Draft, NotifyConfig, UpdateDraft, cron_expression, next_after_due,
        next_fire_ms, problem,
    },
    notify::Notify,
    store,
};
use crate::{
    compute::service as compute,
    governance::{
        audit::{model::Who, service::Uow},
        context::WsCtx,
        orgs::service as orgs,
        workspaces::service as workspaces,
    },
    kernel::{
        auth::{Identity, Kind as IdentityKind, OrgRef},
        error::{Error, Result},
        new_id, now_ms,
        state::App,
    },
};

fn alert_owner(identity: &Identity) -> String {
    format!("user:{}", identity.subject)
}

/// The person whose data rights the alert runs with, signed in as themselves. Only they choose what it asks, when, and who hears.
fn is_owner(identity: &Identity, alert: &Alert) -> bool {
    identity.kind == IdentityKind::Person
        && identity.actor.is_none()
        && alert.owner == alert_owner(identity)
}

/// Who may stop an alert: its owner, or a workspace admin (who may not change or run it).
fn can_manage(identity: &Identity, standing: workspaces::Standing, alert: &Alert) -> bool {
    standing.is_admin() || is_owner(identity, alert)
}

/// The alert, for its owner alone: anyone else is told there is none, and the refusal is audited.
async fn owned(app: &App, ctx: &WsCtx, id: &str, action: &'static str) -> Result<Alert> {
    let alert = store::get(app.db.pool(), &ctx.workspace.id, id)
        .await?
        .ok_or_else(missing)?;
    if is_owner(&ctx.identity, &alert) {
        return Ok(alert);
    }
    crate::governance::audit::service::record(
        app,
        &ctx.workspace.org_id,
        &Who::of(&ctx.identity),
        action,
        &format!("alert {id}"),
        "denied",
    )
    .await?;
    Err(missing())
}

#[derive(serde::Serialize, utoipa::ToSchema)]
pub struct AlertView {
    id: String,
    org_id: String,
    workspace_id: String,
    name: String,
    owner: String,
    cadence_kind: String,
    cadence: String,
    state: String,
    last_checked_ms: i64,
    shared: bool,
    next_run_ms: i64,
    created_ms: i64,
    updated_ms: i64,
    redacted: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    sql: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    condition: Option<super::model::AlertCondition>,
    #[serde(skip_serializing_if = "Option::is_none")]
    last_state: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    last_value: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    last_error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    notify: Option<NotifyConfig>,
}

/// A shared alert only shows query details to users who may read its data.
async fn view(app: &App, ctx: &WsCtx, alert: &Alert) -> Result<AlertView> {
    let owner = is_owner(&ctx.identity, alert);
    let readable = owner || reads(app, ctx, alert).await?;
    Ok(AlertView {
        id: alert.id.clone(),
        org_id: alert.org_id.clone(),
        workspace_id: alert.workspace_id.clone(),
        name: alert.name.clone(),
        owner: alert.owner.clone(),
        cadence_kind: alert.cadence_kind.clone(),
        cadence: alert.cadence.clone(),
        state: alert.state.clone(),
        last_checked_ms: alert.last_checked_ms,
        shared: alert.shared,
        next_run_ms: alert.next_run_ms,
        created_ms: alert.created_ms,
        updated_ms: alert.updated_ms,
        redacted: !readable,
        sql: readable.then(|| alert.sql.clone()),
        condition: readable.then(|| alert.condition.clone()),
        last_state: readable.then(|| alert.last_state.clone()),
        last_value: readable.then(|| alert.last_value.clone()),
        last_error: readable.then(|| alert.last_error.clone()),
        notify: owner.then(|| alert.notify.clone()),
    })
}

async fn reads(app: &App, ctx: &WsCtx, alert: &Alert) -> Result<bool> {
    compute::may_read_all(
        app,
        &ctx.identity,
        &ctx.workspace.id,
        &ctx.workspace.org_id,
        &ctx.sides,
        &alert.sql,
    )
    .await
}

fn can_view(identity: &Identity, standing: workspaces::Standing, alert: &Alert) -> bool {
    can_manage(identity, standing, alert) || alert.shared
}

fn missing() -> Error {
    Error::NotFound("no such alert".into())
}

fn scheduled_identity(alert: &Alert, subject: &str, groups: Vec<String>) -> Identity {
    Identity {
        subject: subject.to_owned(),
        kind: IdentityKind::Person,
        client: "alert-worker".into(),
        name: subject.to_owned(),
        email: String::new(),
        groups,
        orgs: if alert.org_id.starts_with("personal:") {
            vec![]
        } else {
            vec![OrgRef {
                id: alert.org_id.clone(),
                alias: alert.org_id.clone(),
            }]
        },
        roles: vec![],
        actor: None,
        scope: None,
        confined_to: None,
        only_catalogs: None,
    }
}

async fn validate_notify(app: &App, workspace: &str, notify: &NotifyConfig) -> Result<()> {
    match notify {
        NotifyConfig::Webhook { reference } => {
            let secret_ref = crate::kernel::addresses::webhook_reference(workspace, reference)?;
            let vault = app.vault.as_deref().ok_or_else(|| {
                Error::Unavailable("this installation has no vault for webhook secrets".into())
            })?;
            let raw = vault
                .get(&secret_ref)
                .await
                .map_err(|_| Error::Unavailable("the webhook secret could not be read".into()))?;
            super::notify::parse_webhook_url(&raw).map_err(|_| {
                Error::Invalid("the webhook secret must contain a public HTTPS URL".into())
            })?;
        }
        NotifyConfig::Email { to } => {
            if to.is_empty()
                || !to
                    .iter()
                    .all(|a| crate::kernel::addresses::valid_recipient(a))
            {
                return Err(Error::Invalid(
                    "email notification needs recipients that are email addresses".into(),
                ));
            }
        }
    }
    Ok(())
}

fn draft_cadence(draft: &Draft) -> Result<(&'static str, String)> {
    match (draft.cron.as_deref(), draft.interval_seconds) {
        (Some(cron), None) => {
            let expr = cron_expression(cron).map_err(|msg| Error::Invalid(msg.into()))?;
            Ok(("cron", expr))
        }
        (None, Some(seconds)) => {
            let seconds_str = seconds.to_string();
            next_fire_ms("interval", &seconds_str, now_ms())
                .map_err(|msg| Error::Invalid(msg.into()))?;
            Ok(("interval", seconds_str))
        }
        _ => Err(Error::Invalid(
            "give exactly one of cron or interval_seconds".into(),
        )),
    }
}

/// Creates a new alert on a query.
///
/// # Errors
/// Invalid draft, caller not entitled to `sql-access`, or webhook validation failure.
pub async fn create(app: &App, ctx: &WsCtx, draft: Draft) -> Result<Alert> {
    if ctx.identity.kind != IdentityKind::Person || ctx.identity.actor.is_some() {
        return Err(Error::NotFound("not found".into()));
    }
    if let Some(p) = problem(&draft) {
        return Err(Error::Invalid(p.into()));
    }
    if !workspaces::entitled(
        app,
        &ctx.identity,
        &ctx.workspace.id,
        ctx.standing,
        "sql-access",
    )
    .await?
    {
        crate::governance::audit::service::record(
            app,
            &ctx.workspace.org_id,
            &Who::of(&ctx.identity),
            "alert.create",
            &format!("workspace {}", ctx.workspace.id),
            "denied",
        )
        .await?;
        return Err(Error::Denied(crate::kernel::error::Denied {
            action: "create alert",
            target: format!("sql-access in {}", ctx.workspace.name),
        }));
    }

    validate_notify(app, &ctx.workspace.id, &draft.notify).await?;
    let (cadence_kind, cadence) = draft_cadence(&draft)?;
    let now = now_ms();
    let next_run_ms =
        next_fire_ms(cadence_kind, &cadence, now).map_err(|msg| Error::Invalid(msg.into()))?;

    let owner = alert_owner(&ctx.identity);
    let alert = Alert {
        id: new_id(),
        org_id: ctx.workspace.org_id.clone(),
        workspace_id: ctx.workspace.id.clone(),
        name: draft.name.trim().into(),
        owner: owner.clone(),
        sql: draft.sql,
        condition: draft.condition,
        cadence_kind: cadence_kind.into(),
        cadence,
        notify: draft.notify,
        state: "active".into(),
        last_checked_ms: 0,
        last_state: String::new(),
        last_value: String::new(),
        shared: draft.shared,
        next_run_ms,
        last_error: String::new(),
        created_ms: now,
        updated_ms: now,
    };

    let mut uow = Uow::begin(app).await?;
    if orgs::is_erasing_in(&mut uow.tx, &alert.org_id, &owner).await? {
        return Err(Error::Conflict("the alert owner is being erased".into()));
    }
    store::insert(&mut *uow.tx, &alert).await?;
    uow.audit(
        &alert.org_id,
        &Who::of(&ctx.identity),
        "alert.create",
        &format!("alert {}", alert.id),
        "ok",
    )
    .await?;
    uow.commit().await?;

    Ok(alert)
}

/// Retrieves an alert if the caller may view it.
///
/// # Errors
/// `NotFound` if not found or the caller has no access.
pub async fn get(app: &App, ctx: &WsCtx, id: &str) -> Result<AlertView> {
    let alert = store::get(app.db.pool(), &ctx.workspace.id, id)
        .await?
        .ok_or_else(missing)?;
    if can_view(&ctx.identity, ctx.standing, &alert) {
        view(app, ctx, &alert).await
    } else {
        Err(missing())
    }
}

/// Lists alerts in the workspace visible to the caller.
pub async fn list(app: &App, ctx: &WsCtx) -> Result<Vec<AlertView>> {
    let mut seen = Vec::new();
    for alert in store::list(app.db.pool(), &ctx.workspace.id).await? {
        if can_view(&ctx.identity, ctx.standing, &alert) {
            seen.push(view(app, ctx, &alert).await?);
        }
    }
    Ok(seen)
}

/// Updates an alert. Only its owner may.
///
/// # Errors
/// `NotFound` or invalid update parameters.
pub async fn update(app: &App, ctx: &WsCtx, id: &str, draft: UpdateDraft) -> Result<Alert> {
    let mut alert = owned(app, ctx, id, "alert.update").await?;

    if let Some(name) = draft.name {
        if !super::model::valid_name(&name) {
            return Err(Error::Invalid(
                "an alert needs a name of at most 120 characters, on one line".into(),
            ));
        }
        alert.name = name.trim().into();
    }
    if let Some(sql) = draft.sql {
        if sql.trim().is_empty() || sql.len() > super::model::MAX_SQL {
            return Err(Error::Invalid("invalid sql statement".into()));
        }
        alert.sql = sql;
    }
    if let Some(cond) = draft.condition {
        if cond.op.needs_column() && cond.column.trim().is_empty() {
            return Err(Error::Invalid(
                "the alert condition needs a column name".into(),
            ));
        }
        alert.condition = cond;
    }
    if let Some(notify) = draft.notify {
        validate_notify(app, &ctx.workspace.id, &notify).await?;
        alert.notify = notify;
    }
    if let Some(shared) = draft.shared {
        alert.shared = shared;
    }
    match (draft.cron.as_deref(), draft.interval_seconds) {
        (Some(cron), None) => {
            let expr = cron_expression(cron).map_err(|m| Error::Invalid(m.into()))?;
            alert.cadence_kind = "cron".into();
            alert.cadence = expr;
            alert.next_run_ms = next_fire_ms("cron", &alert.cadence, now_ms())
                .map_err(|m| Error::Invalid(m.into()))?;
        }
        (None, Some(seconds)) => {
            let sec_str = seconds.to_string();
            next_fire_ms("interval", &sec_str, now_ms()).map_err(|m| Error::Invalid(m.into()))?;
            alert.cadence_kind = "interval".into();
            alert.cadence = sec_str;
            alert.next_run_ms = next_fire_ms("interval", &alert.cadence, now_ms())
                .map_err(|m| Error::Invalid(m.into()))?;
        }
        (Some(_), Some(_)) => {
            return Err(Error::Invalid(
                "give at most one of cron or interval_seconds".into(),
            ));
        }
        (None, None) => {}
    }

    alert.updated_ms = now_ms();

    let mut uow = Uow::begin(app).await?;
    store::update(&mut *uow.tx, &alert).await?;
    uow.audit(
        &alert.org_id,
        &Who::of(&ctx.identity),
        "alert.update",
        &format!("alert {}", alert.id),
        "ok",
    )
    .await?;
    uow.commit().await?;

    Ok(alert)
}

/// Deletes an alert. Only owner or workspace admin may delete.
///
/// # Errors
/// `NotFound`.
pub async fn delete(app: &App, ctx: &WsCtx, id: &str) -> Result<()> {
    let alert = store::get(app.db.pool(), &ctx.workspace.id, id)
        .await?
        .ok_or_else(missing)?;
    if !can_manage(&ctx.identity, ctx.standing, &alert) {
        return Err(missing());
    }

    let mut uow = Uow::begin(app).await?;
    store::delete(&mut *uow.tx, &alert.id).await?;
    uow.audit(
        &alert.org_id,
        &Who::of(&ctx.identity),
        "alert.delete",
        &format!("alert {}", alert.id),
        "ok",
    )
    .await?;
    uow.commit().await?;
    Ok(())
}

async fn set_alert_state(app: &App, ctx: &WsCtx, id: &str, state: &str) -> Result<()> {
    // Resuming makes it run again with the owner's rights: that is the owner's to ask.
    let alert = if state == "active" {
        owned(app, ctx, id, "alert.resume").await?
    } else {
        let alert = store::get(app.db.pool(), &ctx.workspace.id, id)
            .await?
            .ok_or_else(missing)?;
        if !can_manage(&ctx.identity, ctx.standing, &alert) {
            return Err(missing());
        }
        alert
    };

    let next_run = if state == "active" {
        next_fire_ms(&alert.cadence_kind, &alert.cadence, now_ms())
            .map_err(|msg| Error::Invalid(msg.into()))?
    } else {
        alert.next_run_ms
    };

    let mut uow = Uow::begin(app).await?;
    if !store::set_state(&mut *uow.tx, id, state, next_run, "").await? {
        return Err(missing());
    }
    uow.audit(
        &alert.org_id,
        &Who::of(&ctx.identity),
        &format!("alert.{state}"),
        &format!("alert {id}"),
        "ok",
    )
    .await?;
    uow.commit().await
}

pub async fn pause(app: &App, ctx: &WsCtx, id: &str) -> Result<()> {
    set_alert_state(app, ctx, id, "paused").await
}

pub async fn resume(app: &App, ctx: &WsCtx, id: &str) -> Result<()> {
    set_alert_state(app, ctx, id, "active").await
}

/// Executes an alert immediately and records history and any state change notification.
///
/// # Errors
/// `NotFound` or internal compute failure.
pub async fn check_now(app: &App, ctx: &WsCtx, id: &str) -> Result<AlertView> {
    let alert = owned(app, ctx, id, "alert.check").await?;

    evaluate_and_record(app, &alert, now_ms()).await?;

    get(app, ctx, id).await
}

/// Retrieves check history for an alert.
pub async fn history(app: &App, ctx: &WsCtx, id: &str) -> Result<Vec<AlertHistoryItem>> {
    let alert = store::get(app.db.pool(), &ctx.workspace.id, id)
        .await?
        .ok_or_else(missing)?;
    if !can_view(&ctx.identity, ctx.standing, &alert) {
        return Err(missing());
    }
    if !is_owner(&ctx.identity, &alert) && !reads(app, ctx, &alert).await? {
        return Ok(Vec::new());
    }
    store::history(app.db.pool(), &ctx.workspace.id, id).await
}

/// Tick fired from the schedule worker: checks all due alerts.
pub async fn tick(app: &App, now: i64) -> Result<bool> {
    let due_ids = store::due_alert_ids(app.db.pool(), now).await?;
    if due_ids.is_empty() {
        return Ok(false);
    }
    let mut fired_any = false;
    for id in due_ids {
        let Some(alert) = store::get_by_id(app.db.pool(), &id).await? else {
            continue;
        };
        if alert.state != "active" || alert.next_run_ms > now {
            continue;
        }
        let next = next_after_due(&alert.cadence_kind, &alert.cadence, alert.next_run_ms, now)
            .map_err(|m| Error::Internal(m.into()))?;
        if !store::advance_alert(app.db.pool(), &alert.id, alert.next_run_ms, next).await? {
            continue;
        }
        evaluate_and_record(app, &alert, now).await?;
        fired_any = true;
    }
    Ok(fired_any)
}

async fn pause_for_lost_access(app: &App, alert: &Alert) -> Result<()> {
    let mut uow = Uow::begin(app).await?;
    if !store::set_state(
        &mut *uow.tx,
        &alert.id,
        "paused",
        alert.next_run_ms,
        "access changed; alert paused",
    )
    .await?
    {
        return Ok(());
    }
    uow.audit(
        &alert.org_id,
        &Who::system(&alert.owner),
        "alert.paused",
        &format!("alert {}", alert.id),
        "denied",
    )
    .await?;
    uow.commit().await
}

async fn record_check_result(
    app: &App,
    alert: &Alert,
    now: i64,
    value: &str,
    verdict: &str,
    notified: bool,
    error: &str,
) -> Result<()> {
    let item = AlertHistoryItem {
        id: new_id(),
        alert_id: alert.id.clone(),
        workspace_id: alert.workspace_id.clone(),
        checked_ms: now,
        value: value.to_owned(),
        verdict: verdict.to_owned(),
        notified,
        error: error.to_owned(),
    };
    let mut uow = Uow::begin(app).await?;
    store::insert_history(&mut *uow.tx, &item).await?;
    store::update_result(&mut *uow.tx, &alert.id, now, verdict, value, error).await?;
    uow.commit().await
}

#[allow(clippy::too_many_lines)]
async fn evaluate_and_record(app: &App, alert: &Alert, now: i64) -> Result<()> {
    if orgs::is_erasing(app, &alert.org_id, &alert.owner).await? {
        return Ok(());
    }
    let subject = alert.owner.strip_prefix("user:").unwrap_or(&alert.owner);
    let groups = if let Some(directory) = &app.directory {
        directory.groups(subject).await?
    } else {
        Vec::new()
    };
    let identity = scheduled_identity(alert, subject, groups);
    let (workspace, standing) = match workspaces::open(app, &identity, &alert.workspace_id).await {
        Ok(opened) => opened,
        Err(Error::NotFound(_) | Error::Denied(_)) => {
            pause_for_lost_access(app, alert).await?;
            return Ok(());
        }
        Err(e) => return Err(e),
    };

    if !workspaces::entitled(app, &identity, &workspace.id, standing, "sql-access").await? {
        pause_for_lost_access(app, alert).await?;
        return Ok(());
    }

    let sides = orgs::sides(app, &identity, &alert.org_id).await?;
    let ctx = compute::Ctx {
        identity: &identity,
        workspace: &workspace,
        standing,
        sides: &sides,

        pipeline_run: None,
        function_call: None,
    };

    let submitted = compute::submit_sql(
        app,
        &ctx,
        compute::SqlRequest {
            sql: alert.sql.clone(),
            limit: None,
            target: None,
            export: false,
            save: None,
            idempotency_key: None,
        },
    )
    .await;

    let run = match submitted {
        Ok(run) => run,
        Err(Error::NotFound(_) | Error::Denied(_)) => {
            pause_for_lost_access(app, alert).await?;
            return Ok(());
        }
        Err(e) => {
            record_check_result(
                app,
                alert,
                now,
                &alert.last_value,
                "error",
                false,
                &e.to_string(),
            )
            .await?;
            return Ok(());
        }
    };

    let finished = compute::wait(app, &ctx, run, Duration::from_secs(10)).await?;

    let (verdict, value, error) = if finished.state == "succeeded" {
        if let Ok(res_val) = serde_json::from_str::<serde_json::Value>(&finished.result) {
            let cols: Vec<String> = res_val["columns"]
                .as_array()
                .map(|arr| {
                    arr.iter()
                        .filter_map(|c| c["name"].as_str().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default();
            let rows: Vec<Vec<serde_json::Value>> = res_val["rows"]
                .as_array()
                .map(|arr| arr.iter().filter_map(|r| r.as_array().cloned()).collect())
                .unwrap_or_default();
            let (met, actual) = alert.condition.evaluate(&cols, &rows);
            (if met { "triggered" } else { "ok" }, actual, String::new())
        } else {
            ("error", String::new(), "invalid result JSON".into())
        }
    } else {
        ("error", String::new(), finished.error.clone())
    };

    let should_notify = verdict == "triggered" && alert.last_state != "triggered";
    let mut notified = false;
    if should_notify {
        let payload = serde_json::json!({
            "id": new_id(),
            "alert_id": alert.id,
            "name": alert.name,
            "workspace_id": alert.workspace_id,
            "state": "triggered",
            "verdict": verdict,
            "value": value,
            "sql": alert.sql,
            "condition": alert.condition,
            "checked_ms": now,
        });
        let send_res = send_alert(app, &alert.workspace_id, &alert.notify, &payload).await;
        notified = send_res.is_ok();
    }

    record_check_result(app, alert, now, &value, verdict, notified, &error).await
}

/// Triggers an alert notification through the shared notifier.
///
/// # Errors
/// Invalid target, DNS or private-address rejection, vault resolution failure, or delivery failure.
pub async fn send_alert(
    app: &App,
    workspace: &str,
    notify: &NotifyConfig,
    payload: &serde_json::Value,
) -> Result<()> {
    Notify::send(app, workspace, notify, payload).await
}
