//! A person's browser session for `MLflow`'s own screens, framed in the console (proposal 0011). One secret, the cookie `loamz_ml`, kept
//! only as a hash: it stands for the person in one workspace, as their editor does, and it is how the door in front of `MLflow`'s UI knows who
//! is asking. It ends after twelve hours, when the person is unassigned or erased, or the workspace is deleted.

use super::{
    editor::{Snapshot, may_open, snapshot_of},
    model::{EditorSession, workspace_of_tool_host},
    service::open,
    store,
};
use crate::{
    governance::audit::{model::Who, service::Uow},
    kernel::{
        auth::{BI_CLIENT, Identity},
        error::{Error, Result},
        hash_secret, new_secret, now_ms,
        state::App,
    },
};

/// How long a session lasts.
const LIFE_MS: i64 = 12 * 60 * 60 * 1000;

/// How many a person may hold at once (another tab, another device). Renewing makes a new one, so this also keeps the table small.
const MAX_SESSIONS: i64 = 5;

/// A one-time ticket, and when the session it will open ends.
pub struct Ticket {
    pub ticket: String,
    pub expires_ms: i64,
}

/// What redeeming a ticket gave: when the session ends and the cookie to set on `MLflow`'s own address (shown once, never kept).
pub struct Opened {
    pub expires_ms: i64,
    pub cookie: String,
}

/// How long a ticket may wait to be used.
const TICKET_MS: i64 = 60 * 1000;

fn snapshot_json(identity: &Identity) -> Result<String> {
    serde_json::to_string(&Snapshot::of(identity))
        .map_err(|e| Error::Internal(format!("a person is not JSON: {e}")))
}

/// Gives the caller a one-time ticket for `MLflow`'s screens in a workspace. The console hands it to `MLflow`'s own address, which turns it
/// into a session cookie there ([`redeem`]).
///
/// # Errors
/// Not a person of the workspace (an editor, a job, a service or an agent cannot open one).
pub async fn open_ticket(app: &App, identity: &Identity, workspace: &str) -> Result<Ticket> {
    let w = may_open(app, identity, workspace).await?;
    let ticket = new_secret("mt_");
    let now = now_ms();
    let row = EditorSession {
        id_hash: hash_secret(&ticket),
        org_id: w.org_id.clone(),
        workspace_id: w.id.clone(),
        person: identity.subject.clone(),
        identity: snapshot_json(identity)?,
        created_ms: now,
        expires_ms: now + TICKET_MS,
        last_seen_ms: now,
    };
    let mut uow = Uow::begin(app).await?;
    store::insert_ui_ticket(&mut uow.tx, &row).await?;
    uow.audit(
        &w.org_id,
        &Who::of(identity),
        "workspace.mlflow-ui.open",
        &format!("workspace {}", w.id),
        "ok",
    )
    .await?;
    uow.commit().await?;
    Ok(Ticket {
        ticket,
        expires_ms: now + LIFE_MS,
    })
}

/// Turns a ticket into a session, on `MLflow`'s own address: the ticket is used up, must be fresh, and must have been made for the workspace
/// this address belongs to.
///
/// # Errors
/// `Unauthorized` (no such ticket, used, or too old, or the person has left the workspace), `NotFound` (another workspace's address).
pub async fn redeem(app: &App, ticket: &str, forwarded_host: &str) -> Result<Opened> {
    let mut uow = Uow::begin(app).await?;
    let held = store::take_ui_ticket(&mut uow.tx, &hash_secret(ticket)).await?;
    uow.commit().await?;
    let row = held.ok_or(Error::Unauthorized)?;
    let now = now_ms();
    if row.expires_ms < now {
        return Err(Error::Unauthorized);
    }
    if workspace_of_tool_host(forwarded_host).as_deref() != Some(row.workspace_id.as_str()) {
        return Err(Error::NotFound("not found".into()));
    }
    let who = snapshot_of(&row)?.identity(&row.org_id, &row.workspace_id);
    if open(app, &who, &row.workspace_id).await.is_err() {
        return Err(Error::Unauthorized);
    }
    let cookie = new_secret("ms_");
    let session = EditorSession {
        id_hash: hash_secret(&cookie),
        created_ms: now,
        expires_ms: now + LIFE_MS,
        last_seen_ms: now,
        ..row
    };
    let mut uow = Uow::begin(app).await?;
    store::insert_ui_session(&mut uow.tx, &session).await?;
    store::trim_ui_sessions(
        &mut uow.tx,
        &session.workspace_id,
        &session.person,
        MAX_SESSIONS,
        now,
        TOOL_TOKEN_MS,
    )
    .await?;
    uow.commit().await?;
    Ok(Opened {
        expires_ms: session.expires_ms,
        cookie,
    })
}

/// Only a person (not an editor, a job, a service or an agent) has a place in `MLflow`'s own roles.
///
/// # Errors
/// The caller is not a person.
pub fn ensure_person(c: &crate::governance::context::WsCtx) -> Result<()> {
    if c.identity.kind != crate::kernel::auth::Kind::Person
        || c.identity.is_editor()
        || c.identity.scope.is_some()
        || c.identity.actor.is_some()
    {
        return Err(Error::NotFound("not found".into()));
    }
    Ok(())
}

/// Ends all of the caller's sessions for `MLflow`'s screens here (signing out). Fine when there are none.
///
/// # Errors
/// Not part of the workspace.
pub async fn close_session(app: &App, identity: &Identity, workspace: &str) -> Result<()> {
    let (w, _) = open(app, identity, workspace).await?;
    let mut uow = Uow::begin(app).await?;
    store::delete_ui_sessions_of(&mut uow.tx, &w.id, &identity.subject).await?;
    uow.commit().await?;
    Ok(())
}

/// Who a cookie stands for: the person, confined to the one workspace of the site it was sent to.
///
/// # Errors
/// `Unauthorized` (no such session, it ended, or the person is no longer in the workspace), `NotFound` (another workspace's site).
pub async fn identity_of(app: &App, cookie: &str, forwarded_host: &str) -> Result<Identity> {
    let hash = hash_secret(cookie);
    let session = store::ui_session_by_hash(app.db.pool(), &hash)
        .await?
        .ok_or(Error::Unauthorized)?;
    if session.expires_ms < now_ms() {
        return Err(Error::Unauthorized);
    }
    if workspace_of_tool_host(forwarded_host).as_deref() != Some(session.workspace_id.as_str()) {
        return Err(Error::NotFound("not found".into()));
    }
    let who = snapshot_of(&session)?.identity(&session.org_id, &session.workspace_id);
    // Still a member of a workspace that is still there and active? If not, the session is over.
    if open(app, &who, &session.workspace_id).await.is_err() {
        let mut conn = app.db.pool().acquire().await?;
        store::delete_ui_session(&mut conn, &hash).await?;
        return Err(Error::Unauthorized);
    }
    Ok(who)
}

/// How long a tool token lasts.
const TOOL_TOKEN_MS: i64 = 5 * 60 * 1000;

/// A short token for a tool that asks the Data API for a person (Superset's connection, proposal 0019): `bt_…`, the same person and workspace,
/// five minutes, kept only as a hash, with no authority to change who may do what (it is a tool token, see `Identity::is_editor`). The door
/// makes one for each framed request and the tool hands it back on its own calls.
///
/// # Errors
/// Not a person of the workspace.
pub async fn tool_token(app: &App, identity: &Identity, workspace: &str) -> Result<String> {
    // `identity` is the person's framed session (an `editor`-client identity): it is still a member of the workspace or it is nobody.
    let (w, _) = open(app, identity, workspace).await?;
    let token = new_secret("bt_");
    let now = now_ms();
    let row = EditorSession {
        id_hash: hash_secret(&token),
        org_id: w.org_id.clone(),
        workspace_id: w.id.clone(),
        person: identity.subject.clone(),
        identity: snapshot_json(identity)?,
        created_ms: now,
        expires_ms: now + TOOL_TOKEN_MS,
        last_seen_ms: now,
    };
    let mut uow = Uow::begin(app).await?;
    store::purge_ui_sessions(&mut uow.tx, now).await?;
    store::insert_ui_session(&mut uow.tx, &row).await?;
    uow.commit().await?;
    Ok(token)
}

/// Who a tool token stands for: the person, confined to the one workspace, and still a member of it.
///
/// # Errors
/// `Unauthorized`: no such token, it ended, or the person left the workspace.
pub async fn authenticate_tool_token(app: &App, token: &str) -> Result<Identity> {
    let row = store::ui_session_by_hash(app.db.pool(), &hash_secret(token))
        .await?
        .ok_or(Error::Unauthorized)?;
    if row.expires_ms < now_ms() {
        return Err(Error::Unauthorized);
    }
    let mut who = snapshot_of(&row)?.identity(&row.org_id, &row.workspace_id);
    if open(app, &who, &row.workspace_id).await.is_err() {
        return Err(Error::Unauthorized);
    }
    who.client = BI_CLIENT.into();
    Ok(who)
}
