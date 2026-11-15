//! A person's browser session for `MLflow`'s own screens, framed in the console (proposal 0011). One secret, the cookie `loamz_ml`, kept
//! only as a hash: it stands for the person in one workspace, as their editor does, and it is how the door in front of `MLflow`'s UI knows who
//! is asking. It ends after twelve hours, when the person is unassigned or erased, or the workspace is deleted.

use super::{
    editor::{Snapshot, may_open, snapshot_of},
    model::{EditorSession, workspace_of_host},
    service::open,
    store,
};
use crate::{
    governance::audit::{model::Who, service::Uow},
    kernel::{
        auth::Identity,
        error::{Error, Result},
        hash_secret, new_secret, now_ms,
        state::App,
    },
};

/// How long a session lasts.
const LIFE_MS: i64 = 12 * 60 * 60 * 1000;

/// How many a person may hold at once (another tab, another device). Renewing makes a new one, so this also keeps the table small.
const MAX_SESSIONS: i64 = 5;

/// What opening a session gave: when it ends and the cookie to set (shown once, never kept).
pub struct Opened {
    pub expires_ms: i64,
    pub cookie: String,
}

/// Makes or renews the caller's session for `MLflow`'s screens in a workspace.
///
/// # Errors
/// Not a person of the workspace (an editor, a job, a service or an agent cannot open one).
pub async fn open_session(app: &App, identity: &Identity, workspace: &str) -> Result<Opened> {
    let w = may_open(app, identity, workspace).await?;
    let cookie = new_secret("ms_");
    let now = now_ms();
    let session = EditorSession {
        id_hash: hash_secret(&cookie),
        org_id: w.org_id.clone(),
        workspace_id: w.id.clone(),
        person: identity.subject.clone(),
        identity: serde_json::to_string(&Snapshot::of(identity))
            .map_err(|e| Error::Internal(format!("a person is not JSON: {e}")))?,
        created_ms: now,
        expires_ms: now + LIFE_MS,
        last_seen_ms: now,
    };
    let mut uow = Uow::begin(app).await?;
    store::insert_ui_session(&mut uow.tx, &session).await?;
    store::trim_ui_sessions(&mut uow.tx, &w.id, &identity.subject, MAX_SESSIONS, now).await?;
    uow.audit(
        &w.org_id,
        &Who::of(identity),
        "workspace.mlflow-ui.open",
        &format!("workspace {}", w.id),
        "ok",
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
    if workspace_of_host(forwarded_host).as_deref() != Some(session.workspace_id.as_str()) {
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
