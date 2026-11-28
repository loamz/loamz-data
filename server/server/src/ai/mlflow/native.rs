//! `MLflow` with its own access control (proposal 0013). `MLflow` runs with roles, workspaces and `deploy/mlflow/loamz_auth.py`, which trusts one
//! signed header from this server and nothing else. This module is the Data server's half: it signs who is asking, says which workspace, and
//! turns `MLflow`'s answers into ours. Without the door key (`LOAMZ_DATA_MLFLOW_DOOR_KEY_REF`) none of this is used and the earlier gateway,
//! with names made unique by a prefix, runs as before.

use std::future::Future;

use hmac::{Hmac, Mac};
use sha2::Sha256;

use std::collections::HashMap;

use reqwest::Method;
use serde_json::{Value, json};

use super::{service::send, store};
use crate::{
    governance::{
        catalogs::{model::Kind, service as catalogs},
        context::WsCtx,
        iam::service as iam,
    },
    kernel::{
        authz::Privilege,
        error::{Error, Result},
        new_secret, now_ms,
        state::App,
    },
};

/// The header the plugin reads, and the header `MLflow` reads the workspace from.
pub const IDENTITY: &str = "X-Loamz-Identity";
pub const WORKSPACE: &str = "X-MLFLOW-WORKSPACE";
/// The person this server speaks as when it acts for itself (made at start by `MLflow`, an administrator there).
pub const SERVICE: &str = "loamz-data";

/// What a call to `MLflow` is about, carried with the task so the many call sites need not pass it: the workspace, and whether `MLflow` runs
/// with its own access control.
#[derive(Clone)]
pub struct Scope {
    pub workspace: String,
    pub native: bool,
}

tokio::task_local! {
    static SCOPE: Scope;
}

/// Runs `work` as a call about one workspace. Without the door key it only changes nothing.
pub async fn within<F: Future>(app: &App, workspace: &str, work: F) -> F::Output {
    SCOPE
        .scope(
            Scope {
                workspace: workspace.to_owned(),
                native: app.mlflow_door_key.is_some(),
            },
            work,
        )
        .await
}

/// The scope of the call being made, if there is one.
#[must_use]
pub fn current() -> Option<Scope> {
    SCOPE.try_with(Clone::clone).ok()
}

/// Is `MLflow` running with its own workspaces here? Then names are the person's own, with no prefix.
#[must_use]
pub fn plain_names() -> bool {
    current().is_some_and(|s| s.native)
}

/// The name `MLflow` keeps: the person's own when it has workspaces, else made unique per workspace.
#[must_use]
pub fn up_name(workspace: &str, given: &str) -> String {
    if plain_names() {
        given.to_owned()
    } else {
        super::model::upstream_name(workspace, given)
    }
}

/// The name a person sees for what `MLflow` calls `upstream`; None for another workspace's (only when names are prefixed).
#[must_use]
pub fn shown_name(workspace: &str, upstream: &str) -> Option<String> {
    if plain_names() {
        Some(upstream.to_owned())
    } else {
        super::model::public_name(workspace, upstream)
    }
}

/// The filter that keeps a search to this workspace's names: none, when `MLflow`'s workspaces do that.
#[must_use]
pub fn like_workspace(workspace: &str) -> Option<String> {
    (!plain_names()).then(|| format!("name LIKE '{workspace}.%'"))
}

/// `person|seconds|hmac` for the plugin; None without the key.
#[must_use]
pub fn identity_header(app: &App, person: &str) -> Option<String> {
    let key = app.mlflow_door_key.as_deref()?;
    let seconds = now_ms() / 1000;
    let mut mac = Hmac::<Sha256>::new_from_slice(key.as_bytes()).ok()?;
    mac.update(format!("{person}|{seconds}").as_bytes());
    let digest = mac.finalize().into_bytes();
    let hex = digest.iter().fold(String::new(), |mut out, b| {
        use std::fmt::Write;
        let _ = write!(out, "{b:02x}");
        out
    });
    Some(format!("{person}|{seconds}|{hex}"))
}

/// Makes sure `MLflow` has the workspace (made by this server, never by people), once per process for each.
///
/// # Errors
/// `MLflow` did not answer or refused.
pub async fn ensure_workspace(app: &App, ws: &str) -> Result<()> {
    use std::{
        collections::HashSet,
        sync::{Mutex, OnceLock},
    };
    static KNOWN: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    let known = KNOWN.get_or_init(Mutex::default);
    if !enabled(app)
        || known
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .contains(ws)
    {
        return Ok(());
    }
    within(app, "", async {
        match send(
            app,
            Method::GET,
            &format!("api/3.0/mlflow/workspaces/{ws}"),
            &[],
            None,
        )
        .await
        {
            Ok(_) => {}
            Err(Error::NotFound(_)) => match send(
                app,
                Method::POST,
                "api/3.0/mlflow/workspaces",
                &[],
                Some(&json!({"name": ws})),
            )
            .await
            {
                Ok(_) | Err(Error::Conflict(_) | Error::Invalid(_)) => {}
                Err(e) => return Err(e),
            },
            Err(e) => return Err(e),
        }
        Ok(())
    })
    .await?;
    known
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .insert(ws.to_owned());
    Ok(())
}

/// Is `MLflow` running with its own access control here?
#[must_use]
pub fn enabled(app: &App) -> bool {
    app.mlflow_door_key.is_some()
}

/// What `MLflow` calls the level of a person's right to a thing, from what the catalog says: `MANAGE` to manage it, `EDIT` to change it, `READ`
/// to see it, nothing otherwise.
async fn level(
    app: &App,
    c: &WsCtx,
    target: &crate::kernel::authz::Target,
) -> Result<Option<&'static str>> {
    let may = |need| iam::may(app, &c.identity, c.org(), &c.sides, need, target);
    Ok(if may(Privilege::Manage).await? {
        Some("MANAGE")
    } else if may(Privilege::Modify).await? {
        Some("EDIT")
    } else if may(Privilege::Select).await? {
        Some("READ")
    } else {
        None
    })
}

/// What the framed page must never reach, whoever asks: the Assistant (it runs a coding agent on the server's own machine), `MLflow`'s own
/// management of people, roles and workspaces (Loamz owns those), and its telemetry.
#[must_use]
pub fn refused(method: &str, below: &str) -> bool {
    let path = below.trim_matches('/');
    let in_api = |part: &str| path.split('/').any(|p| p == part);
    in_api("assistant")
        || in_api("roles")
        || in_api("ui-telemetry")
        || (in_api("users") && !path.ends_with("users/current"))
        || (in_api("workspaces") && method != "GET")
}

/// Passes one call of the framed page to `MLflow` as the person, who is then held to `MLflow`'s own roles. A refusal becomes "not found", as
/// everywhere else; the answer's internal paths are blanked.
pub async fn pass(
    app: &App,
    c: &WsCtx,
    method: &str,
    below: &str,
    query: Option<&str>,
    body: &[u8],
) -> axum::response::Response {
    use axum::{
        Json,
        http::{HeaderValue, StatusCode, header},
        response::IntoResponse,
    };
    let not_found = || {
        (
            StatusCode::NOT_FOUND,
            Json(json!({"error_code": "RESOURCE_DOES_NOT_EXIST", "message": "not found"})),
        )
            .into_response()
    };
    if refused(method, below) {
        return not_found();
    }
    let (Some(base), Some(identity)) = (
        app.mlflow_url.as_deref(),
        identity_header(app, &c.identity.subject),
    ) else {
        return not_found();
    };
    let mut url = format!(
        "{}/{}",
        base.trim_end_matches('/'),
        below.trim_start_matches('/')
    );
    if let Some(q) = query {
        url.push('?');
        url.push_str(q);
    }
    let Ok(verb) = Method::from_bytes(method.as_bytes()) else {
        return not_found();
    };
    let mut request = super::service::client()
        .request(verb, url)
        .header(IDENTITY, identity)
        .header(WORKSPACE, c.workspace.id.as_str())
        .header(reqwest::header::ACCEPT, "application/json");
    if !body.is_empty() {
        request = request
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .body(body.to_vec());
    }
    let Ok(reply) = request.send().await else {
        return (StatusCode::SERVICE_UNAVAILABLE, "MLflow did not answer").into_response();
    };
    let status = reply.status().as_u16();
    let Ok(bytes) = reply.bytes().await else {
        return (StatusCode::SERVICE_UNAVAILABLE, "MLflow did not answer").into_response();
    };
    // Who may not see a thing is told it is not there; and an identity MLflow did not accept is our fault, not theirs.
    match status {
        403 => return not_found(),
        401 => {
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                "MLflow did not accept this server",
            )
                .into_response();
        }
        _ => {}
    }
    let mut out = match serde_json::from_slice::<Value>(&bytes) {
        Ok(mut value) => {
            blank_locations(&mut value);
            Json(value).into_response()
        }
        Err(_) => (
            StatusCode::from_u16(status).unwrap_or(StatusCode::BAD_GATEWAY),
            bytes.to_vec(),
        )
            .into_response(),
    };
    *out.status_mut() = StatusCode::from_u16(status).unwrap_or(StatusCode::BAD_GATEWAY);
    out.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    out
}

/// Blanks where `MLflow` keeps files, in anything it answers: that is the server's business, not the page's.
fn blank_locations(value: &mut Value) {
    match value {
        Value::Object(map) => {
            for (key, inner) in map.iter_mut() {
                if key == "artifactLocation"
                    || key == "artifactUri"
                    || key == "artifact_location"
                    || key == "artifact_uri"
                {
                    *inner = Value::String(String::new());
                } else {
                    blank_locations(inner);
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(blank_locations),
        _ => {}
    }
}

/// An answer that only says the thing is already there is as good as success.
fn tolerate(r: Result<Value>) -> Result<()> {
    match r {
        Ok(_) | Err(Error::Conflict(_) | Error::Invalid(_)) => Ok(()),
        Err(e) => Err(e),
    }
}

/// Makes `MLflow` know the caller and what they may do in this workspace, from the catalog: the workspace and the person exist there, and
/// one role of theirs (`loamz:<person>`) holds exactly one grant for each experiment, model and prompt they may see, at the level they may
/// use it. Safe to repeat; run when they open `MLflow`, again every few minutes while it stays open, and after they create something.
///
/// # Errors
/// `MLflow` did not answer or refused.
pub async fn sync_person(app: &App, c: &WsCtx) -> Result<()> {
    if !enabled(app) {
        return Ok(());
    }
    within(app, &c.workspace.id, sync_person_in(app, c)).await
}

async fn sync_person_in(app: &App, c: &WsCtx) -> Result<()> {
    let ws = c.workspace.id.as_str();
    let person = c.identity.subject.as_str();
    // The workspace, and the person, exist (made by this server, never by people).
    ensure_workspace(app, ws).await?;
    tolerate(
        send(
            app,
            Method::POST,
            "api/2.0/mlflow/users/create",
            &[],
            Some(&json!({"username": person, "password": new_secret("lm_")})),
        )
        .await,
    )?;
    let role = ensure_role(app, ws, person).await?;
    follow_admin(app, c).await?;
    let wanted = wanted_grants(app, c).await?;
    apply_grants(app, role, wanted).await
}

/// Their one role in this workspace, assigned to them.
async fn ensure_role(app: &App, ws: &str, person: &str) -> Result<i64> {
    let role_name = format!("loamz:{person}");
    let listed = send(
        app,
        Method::GET,
        "api/3.0/mlflow/roles/list",
        &[("workspace", ws)],
        None,
    )
    .await?;
    let found = listed["roles"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|r| r["name"] == role_name.as_str())
        .and_then(|r| r["id"].as_i64());
    let role = if let Some(id) = found {
        id
    } else {
        let made = send(
            app,
            Method::POST,
            "api/3.0/mlflow/roles/create",
            &[],
            Some(&json!({"workspace": ws, "name": role_name})),
        )
        .await?;
        made["role"]["id"]
            .as_i64()
            .ok_or_else(|| Error::Internal("MLflow made a role without an id".into()))?
    };
    tolerate(
        send(
            app,
            Method::POST,
            "api/3.0/mlflow/roles/assign",
            &[],
            Some(&json!({"username": person, "role_id": role})),
        )
        .await,
    )?;

    Ok(role)
}

/// A workspace's admins here are its administrators there: `MLflow`'s seeded `admin` role (`MANAGE` on everything in the workspace) is what
/// lets someone run its evaluation datasets, judges, review queues and gateway, which have no catalog objects of ours yet. Everyone else
/// does not hold it.
async fn follow_admin(app: &App, c: &WsCtx) -> Result<()> {
    let ws = c.workspace.id.as_str();
    let person = c.identity.subject.as_str();
    let listed = send(
        app,
        Method::GET,
        "api/3.0/mlflow/roles/list",
        &[("workspace", ws)],
        None,
    )
    .await?;
    let Some(admin) = listed["roles"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|r| r["name"] == "admin")
        .and_then(|r| r["id"].as_i64())
    else {
        return Ok(());
    };
    let body = json!({"username": person, "role_id": admin});
    if c.standing.is_admin() {
        tolerate(
            send(
                app,
                Method::POST,
                "api/3.0/mlflow/roles/assign",
                &[],
                Some(&body),
            )
            .await,
        )
    } else {
        match send(
            app,
            Method::DELETE,
            "api/3.0/mlflow/roles/unassign",
            &[],
            Some(&body),
        )
        .await
        {
            Ok(_) | Err(Error::NotFound(_) | Error::Invalid(_)) => Ok(()),
            Err(e) => Err(e),
        }
    }
}

/// What the catalog says they may do with each object, as `MLflow` names it.
async fn wanted_grants(app: &App, c: &WsCtx) -> Result<HashMap<(String, String), &'static str>> {
    let ws = c.workspace.id.as_str();
    let mut wanted: HashMap<(String, String), &'static str> = HashMap::new();
    for (kind, upstream, securable) in store::objects_of_workspace(app.db.pool(), ws).await? {
        let Ok((entry, target)) = catalogs::target_in(app, ws, c.org(), &securable).await else {
            continue;
        };
        let resource = match (kind.as_str(), entry.kind) {
            ("experiment", Kind::Experiment) => "experiment",
            ("model", Kind::Model) => "registered_model",
            ("model", Kind::Prompt) => "prompt",
            ("skill", Kind::Skill) => "skill",
            ("mcp_server", Kind::McpServer) => "mcp_server",
            _ => continue,
        };
        if let Some(permission) = level(app, c, &target).await? {
            wanted.insert((resource.to_owned(), upstream), permission);
        }
    }
    // The AI gateway's endpoints the person was given (proposal 0015): `USE`, keyed by MLflow's generated id.
    for endpoint in super::gateway_access::usable_by(app, c).await? {
        wanted.insert(("gateway_endpoint".to_owned(), endpoint), "USE");
    }
    Ok(wanted)
}

/// Changes what the role holds to match.
async fn apply_grants(
    app: &App,
    role: i64,
    mut wanted: HashMap<(String, String), &'static str>,
) -> Result<()> {
    let held = send(
        app,
        Method::GET,
        "api/3.0/mlflow/roles/permissions/list",
        &[("role_id", &role.to_string())],
        None,
    )
    .await?;
    for p in held["role_permissions"].as_array().into_iter().flatten() {
        let (Some(id), Some(kind), Some(pattern), Some(permission)) = (
            p["id"].as_i64(),
            p["resource_type"].as_str(),
            p["resource_pattern"].as_str(),
            p["permission"].as_str(),
        ) else {
            continue;
        };
        match wanted.remove(&(kind.to_owned(), pattern.to_owned())) {
            Some(want) if want == permission => {}
            Some(want) => {
                send(
                    app,
                    Method::PATCH,
                    "api/3.0/mlflow/roles/permissions/update",
                    &[],
                    Some(&json!({"role_permission_id": id, "permission": want})),
                )
                .await?;
            }
            None => {
                send(
                    app,
                    Method::DELETE,
                    "api/3.0/mlflow/roles/permissions/remove",
                    &[],
                    Some(&json!({"role_permission_id": id})),
                )
                .await?;
            }
        }
    }
    for ((kind, pattern), permission) in wanted {
        send(
            app,
            Method::POST,
            "api/3.0/mlflow/roles/permissions/add",
            &[],
            Some(&json!({"role_id": role, "resource_type": kind, "resource_pattern": pattern, "permission": permission})),
        )
        .await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn names_are_prefixed_only_without_the_workspaces_of_mlflow() {
        assert_eq!(
            up_name("w1", "a.b.c"),
            super::super::model::upstream_name("w1", "a.b.c")
        );
        let plain = SCOPE
            .scope(
                Scope {
                    workspace: "w1".into(),
                    native: true,
                },
                async { (up_name("w1", "a.b.c"), like_workspace("w1")) },
            )
            .await;
        assert_eq!(plain, ("a.b.c".to_owned(), None));
    }
}
