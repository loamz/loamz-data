//! A person's code editor in a workspace (proposal 0010): who it is to this server, and who may reach it.
//!
//! Two secrets, both random, both kept only as hashes:
//! - the **cookie** (`loamz_ide`) the browser sends to `/ide/`, which the proxy's sign-in check reads: it lets one person's browser reach
//!   one person's editor, on one workspace's site;
//! - the **token** (`et_…`) the editor itself speaks to this API with: the person's rights in that workspace alone.
//!
//! One session per person and workspace. Opening again replaces it (new cookie, new token), and it ends when the person stops the
//! editor, is unassigned, is erased, the workspace is deleted, or twelve hours pass.

use serde::{Deserialize, Serialize};

use super::{
    model::{EDITOR_TOKEN_PREFIX, EditorSession, Workspace, workspace_of_host},
    service::{deny, open},
    store,
};
use crate::{
    governance::audit::{
        model::Who,
        service::{Uow, record},
    },
    kernel::{
        auth::{EDITOR_CLIENT, Identity, Kind, OrgRef},
        editors::State,
        error::{Error, Result},
        hash_secret, new_secret, now_ms,
        state::App,
    },
};

/// How long a session and its token last.
const LIFE_MS: i64 = 12 * 60 * 60 * 1000;

/// The person as they were when the editor was opened. The groups are the ones they had then: opening again renews them.
#[derive(Serialize, Deserialize)]
pub(super) struct Snapshot {
    subject: String,
    name: String,
    email: String,
    groups: Vec<String>,
}

impl Snapshot {
    pub(super) fn of(i: &Identity) -> Self {
        Self {
            subject: i.subject.clone(),
            name: i.name.clone(),
            email: i.email.clone(),
            groups: i.groups.clone(),
        }
    }

    /// The person, speaking from their editor: confined to the one workspace, with no roles and nobody acting for them.
    pub(super) fn identity(self, org: &str, workspace: &str) -> Identity {
        Identity {
            subject: self.subject,
            kind: Kind::Person,
            client: EDITOR_CLIENT.into(),
            name: self.name,
            email: self.email,
            groups: self.groups,
            // A personal space is the person's own and needs no organization; for an organization the id is its name.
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
            confined_to: Some(workspace.to_owned()),
            only_catalogs: None,
        }
    }
}

pub(super) fn snapshot_of(s: &EditorSession) -> Result<Snapshot> {
    serde_json::from_str(&s.identity).map_err(|e| {
        Error::Internal(format!(
            "an editor session holds a person that is not JSON: {e}"
        ))
    })
}

/// What opening the editor gave: how far along it is, when this ends, and the cookie to set (shown once, never kept).
pub struct Opened {
    pub state: State,
    pub expires_ms: i64,
    pub cookie: String,
}

pub(super) async fn may_open(app: &App, identity: &Identity, workspace: &str) -> Result<Workspace> {
    let (w, _) = open(app, identity, workspace).await?;
    // A person opens their own editor: not an editor (it cannot make another), not a job, not a service, not an agent acting for them.
    if identity.kind != Kind::Person
        || identity.is_editor()
        || identity.scope.is_some()
        || identity.actor.is_some()
    {
        return Err(deny(app, identity, &w, "open an editor").await);
    }
    Ok(w)
}

/// Makes or renews the caller's editor session, and asks the editor host to start their editor with a new token.
///
/// # Errors
/// Not part of the workspace, not a person, or no editor is set up on this server.
pub async fn open_session(app: &App, identity: &Identity, workspace: &str) -> Result<Opened> {
    let w = may_open(app, identity, workspace).await?;
    let host = app
        .editors
        .as_ref()
        .ok_or_else(|| Error::Unavailable("the editor is not set up on this server".into()))?;
    let cookie = new_secret("is_");
    let token = new_secret(EDITOR_TOKEN_PREFIX);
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
    store::delete_editor_sessions_of(&mut uow.tx, &w.id, &identity.subject).await?;
    store::insert_editor_session(&mut uow.tx, &session).await?;
    store::insert_editor_token(&mut uow.tx, &hash_secret(&token), &session).await?;
    uow.audit(
        &w.org_id,
        &Who::of(identity),
        "workspace.editor.open",
        &format!("workspace {}", w.id),
        "ok",
    )
    .await?;
    uow.commit().await?;
    let state = match host.ensure(&identity.subject, &w.id, &token).await {
        Ok(editor) => {
            let _ = record(
                app,
                &w.org_id,
                &Who::of(identity),
                "workspace.editor.start",
                &format!("workspace {}", w.id),
                editor.state.as_str(),
            )
            .await;
            editor.state
        }
        Err(e) => {
            tracing::warn!(error = ?e, "the editor host could not start an editor");
            let _ = record(
                app,
                &w.org_id,
                &Who::of(identity),
                "workspace.editor.start",
                &format!("workspace {}", w.id),
                "failed",
            )
            .await;
            State::Failed
        }
    };
    Ok(Opened {
        state,
        expires_ms: session.expires_ms,
        cookie,
    })
}

/// Stops the caller's editor and ends their session. Fine when there is none.
///
/// # Errors
/// Not part of the workspace.
pub async fn close_session(app: &App, identity: &Identity, workspace: &str) -> Result<()> {
    let (w, _) = open(app, identity, workspace).await?;
    let mut uow = Uow::begin(app).await?;
    let ended = store::delete_editor_sessions_of(&mut uow.tx, &w.id, &identity.subject).await?;
    if ended > 0 {
        uow.audit(
            &w.org_id,
            &Who::of(identity),
            "workspace.editor.stop",
            &format!("workspace {}", w.id),
            "ok",
        )
        .await?;
    }
    uow.commit().await?;
    stop_host(app, &identity.subject, &w.id).await;
    Ok(())
}

/// Ends a person's session as part of a change that is already in a transaction (they were unassigned): the session and its token go
/// with the assignment. Returns whether there was one; the caller stops the editor itself after the commit ([`stop_host`]).
///
/// # Errors
/// The database could not be reached.
pub async fn end_in(
    uow: &mut Uow<'_>,
    org: &str,
    by: &Who,
    workspace: &str,
    principal: &str,
) -> Result<bool> {
    let Some(person) = principal.strip_prefix("user:") else {
        return Ok(false);
    };
    store::delete_ui_sessions_of(&mut uow.tx, workspace, person).await?;
    let ended = store::delete_editor_sessions_of(&mut uow.tx, workspace, person).await?;
    if ended > 0 {
        uow.audit(
            org,
            by,
            "workspace.editor.stop",
            &format!("workspace {workspace} <- user:{person}"),
            "ok",
        )
        .await?;
    }
    Ok(ended > 0)
}

/// Ends every session of a person who was erased, in the transaction that erases them.
///
/// # Errors
/// The database could not be reached.
pub async fn forget_person(uow: &mut Uow<'_>, principal: &str) -> Result<()> {
    if let Some(person) = principal.strip_prefix("user:") {
        store::delete_editor_sessions_of_person(&mut uow.tx, person).await?;
        store::delete_git_credentials_of_person(&mut uow.tx, person).await?;
        store::delete_ui_sessions_of_person(&mut uow.tx, person).await?;
    }
    Ok(())
}

/// Stops a person's editor, as best it can: the session is already gone, so a host that cannot be reached only leaves an editor that
/// no one can reach, and the host's own idle stop ends it.
pub async fn stop_host(app: &App, person: &str, workspace: &str) {
    let Some(host) = app.editors.as_ref() else {
        return;
    };
    if let Err(e) = host.stop(person, workspace).await {
        tracing::warn!(error = ?e, "the editor host could not stop an editor");
    }
}

/// Who the editor behind a valid cookie is, for the proxy.
pub struct Reached {
    pub person: String,
    pub workspace: String,
    /// The private address of that person's editor.
    pub upstream: String,
}

/// The proxy's question on every request: may this browser reach an editor, and which one? `forwarded_host` is the site the request was
/// made to; a cookie works only on its own workspace's site.
///
/// # Errors
/// `Unauthorized` (no session, expired, or the person is no longer in the workspace), `NotFound` (another workspace's site),
/// `Unavailable` (the editor is not running yet).
pub async fn authorize(app: &App, cookie: &str, forwarded_host: &str) -> Result<Reached> {
    let hash = hash_secret(cookie);
    let session = store::editor_session_by_hash(app.db.pool(), &hash)
        .await?
        .ok_or(Error::Unauthorized)?;
    let now = now_ms();
    if session.expires_ms < now {
        return Err(Error::Unauthorized);
    }
    if workspace_of_host(forwarded_host).as_deref() != Some(session.workspace_id.as_str()) {
        return Err(Error::NotFound("not found".into()));
    }
    let who = snapshot_of(&session)?.identity(&session.org_id, &session.workspace_id);
    // Still a member of a workspace that is still there and active? If not, the session is over.
    if open(app, &who, &session.workspace_id).await.is_err() {
        let mut conn = app.db.pool().acquire().await?;
        store::delete_editor_session(&mut conn, &hash).await?;
        drop(conn);
        stop_host(app, &session.person, &session.workspace_id).await;
        return Err(Error::Unauthorized);
    }
    let host = app
        .editors
        .as_ref()
        .ok_or_else(|| Error::Unavailable("the editor is not set up on this server".into()))?;
    let editor = host
        .status(&session.person, &session.workspace_id)
        .await?
        .filter(|e| e.state == State::Running)
        .ok_or_else(|| Error::Unavailable("the editor is starting".into()))?;
    store::touch_editor_session(app.db.pool(), &hash, now).await?;
    Ok(Reached {
        person: session.person,
        workspace: session.workspace_id,
        upstream: editor.upstream,
    })
}

/// Who an editor token stands for: the person, in the one workspace it was made for.
///
/// # Errors
/// The token is not one we know, or has ended.
pub async fn authenticate(app: &App, token: &str) -> Result<Identity> {
    let row = store::editor_token(app.db.pool(), &hash_secret(token))
        .await?
        .ok_or(Error::Unauthorized)?;
    let now = now_ms();
    if row.token_expires_ms < now || row.session_expires_ms < now {
        return Err(Error::Unauthorized);
    }
    let snapshot: Snapshot = serde_json::from_str(&row.identity).map_err(|e| {
        Error::Internal(format!(
            "an editor session holds a person that is not JSON: {e}"
        ))
    })?;
    Ok(snapshot.identity(&row.org_id, &row.workspace_id))
}
