//! A person's sign-in for the git hosts their editor clones from and pushes to (proposal 0010, stage 6). The token is the person's own,
//! typed once in the console and kept in the vault, never in the database. Only the person can save or remove one, and only in their own
//! browser session; the editor's token may ask for it back (that is what `git-credential-loamz` does) but can never save or change one.

use super::{service::open, store};
use crate::{
    governance::audit::{model::Who, service::Uow},
    kernel::{
        auth::Identity,
        error::{Error, Result},
        now_ms,
        state::App,
    },
};

/// What a person may see of their own sign-ins: never the token.
pub struct Saved {
    pub host: String,
    pub username: String,
    pub created_ms: i64,
}

fn person_of(identity: &Identity) -> Result<&str> {
    // Only a person has git sign-ins: not a service principal, and not an agent or a job acting for one.
    if identity.confined_to.is_some() || identity.scope.is_some() || identity.actor.is_some() {
        return Err(Error::NotFound("not found".into()));
    }
    Ok(&identity.subject)
}

fn valid_host(app: &App, host: &str) -> Result<()> {
    if app.git_hosts.iter().any(|h| h == host) {
        Ok(())
    } else {
        Err(Error::Invalid(format!(
            "{host} is not a git host this workspace allows: {}",
            app.git_hosts.join(", ")
        )))
    }
}

fn path_of(person: &str, workspace: &str, host: &str) -> String {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(format!("{workspace}\n{person}\n{host}").as_bytes());
    let hex = digest.iter().fold(String::new(), |mut out, b| {
        use std::fmt::Write;
        let _ = write!(out, "{b:02x}");
        out
    });
    format!("git-credentials/{hex}")
}

/// The person's saved sign-ins in a workspace (hosts and user names).
///
/// # Errors
/// Not a member of the workspace.
pub async fn list(app: &App, identity: &Identity, workspace: &str) -> Result<Vec<Saved>> {
    open(app, identity, workspace).await?;
    let person = editor_person(identity)?;
    Ok(store::git_credentials(app.db.pool(), person, workspace)
        .await?
        .into_iter()
        .map(|g| Saved {
            host: g.host,
            username: g.username,
            created_ms: g.created_ms,
        })
        .collect())
}

/// An editor token is the person, confined to one workspace: it may read what is theirs but never write.
fn editor_person(identity: &Identity) -> Result<&str> {
    if identity.scope.is_some() || identity.actor.is_some() || identity.subject.starts_with("sp:") {
        return Err(Error::NotFound("not found".into()));
    }
    Ok(&identity.subject)
}

/// Saves or replaces the person's token for a host.
///
/// # Errors
/// Not a member, not their own session, the host is not allowed, the values are empty or too long, or the vault is unavailable.
pub async fn save(
    app: &App,
    identity: &Identity,
    workspace: &str,
    host: &str,
    username: &str,
    token: &str,
) -> Result<()> {
    let (w, _) = open(app, identity, workspace).await?;
    let person = person_of(identity)?;
    valid_host(app, host)?;
    let (username, token) = (username.trim(), token.trim());
    if username.is_empty() || username.len() > 100 || token.is_empty() || token.len() > 4096 {
        return Err(Error::Invalid(
            "give a user name (up to 100 characters) and a token (up to 4096)".into(),
        ));
    }
    let vault = app
        .vault
        .as_deref()
        .ok_or_else(|| Error::Unavailable("vault unavailable".into()))?;
    let path = path_of(person, workspace, host);
    let version = vault
        .write_version(&path, &serde_json::json!({"token": token}))
        .await
        .map_err(|_| Error::Unavailable("vault unavailable".into()))?;
    let saved = store::GitCredential {
        host: host.to_owned(),
        username: username.to_owned(),
        secret_path: path.clone(),
        secret_version: version,
        created_ms: now_ms(),
    };
    let mut uow = Uow::begin(app).await?;
    store::put_git_credential(&mut uow.tx, person, workspace, &saved).await?;
    uow.audit(
        &w.org_id,
        &Who::of(identity),
        "workspace.git-credential.save",
        host,
        "ok",
    )
    .await?;
    uow.commit().await?;
    // The earlier versions are no use any more; failing to destroy them leaves old tokens in the vault, which a later save cleans up.
    if version > 1 {
        let old: Vec<i64> = (1..version).collect();
        let _ = vault.destroy_versions(&path, &old).await;
    }
    Ok(())
}

/// Removes the person's token for a host.
///
/// # Errors
/// Not a member, not their own session, or there is none for that host.
pub async fn remove(app: &App, identity: &Identity, workspace: &str, host: &str) -> Result<()> {
    let (w, _) = open(app, identity, workspace).await?;
    let person = person_of(identity)?;
    let mut uow = Uow::begin(app).await?;
    if !store::delete_git_credential(&mut uow.tx, person, workspace, host).await? {
        return Err(Error::NotFound("not found".into()));
    }
    uow.audit(
        &w.org_id,
        &Who::of(identity),
        "workspace.git-credential.remove",
        host,
        "ok",
    )
    .await?;
    uow.commit().await?;
    if let Some(vault) = app.vault.as_deref() {
        let _ = vault.destroy_path(&path_of(person, workspace, host)).await;
    }
    Ok(())
}

/// What git needs to sign in to a host: the user name and token. For the person's own editor (or the person); audited every time.
///
/// # Errors
/// Not a member, or there is no sign-in saved for that host.
pub async fn reveal(
    app: &App,
    identity: &Identity,
    workspace: &str,
    host: &str,
) -> Result<(String, String)> {
    let (w, _) = open(app, identity, workspace).await?;
    let person = editor_person(identity)?;
    let gone = || Error::NotFound("not found".into());
    let saved = store::git_credential_of(app.db.pool(), person, workspace, host)
        .await?
        .ok_or_else(gone)?;
    let vault = app
        .vault
        .as_deref()
        .ok_or_else(|| Error::Unavailable("vault unavailable".into()))?;
    let secret = vault
        .read_version(&saved.secret_path, saved.secret_version)
        .await
        .map_err(|_| Error::Unavailable("vault unavailable".into()))?;
    let token = secret
        .get("token")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(gone)?
        .to_owned();
    let mut uow = Uow::begin(app).await?;
    uow.audit(
        &w.org_id,
        &Who::of(identity),
        "workspace.git-credential.use",
        host,
        "ok",
    )
    .await?;
    uow.commit().await?;
    Ok((saved.username, token))
}
