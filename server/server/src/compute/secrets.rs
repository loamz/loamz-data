//! Secrets for jobs (proposal 0010, stage 3): a database password or an API key that a pipeline needs and its code must not hold. A
//! workspace's admins save one by name (write-only: nobody can read it back); a job that names it is handed the value as the
//! environment variable `LOAMZ_SECRET_<NAME>` when it starts, and `loamz.secret("name")` reads it. The value lives in the vault; the run's
//! record holds only the name, and the machine scrubs the value from the output it reports.

use std::collections::BTreeMap;

use axum::{Json, body::Bytes, extract::State, http::StatusCode};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::Row;
use utoipa::{OpenApi, ToSchema};

use crate::{
    governance::{
        audit::{model::Who, service::Uow},
        context::WsCtx,
        workspaces::service::{deny, open},
    },
    kernel::{
        auth::Identity,
        error::{Error, Result},
        http::{Routes, json as body_json},
        now_ms,
        openapi::Problem,
        state::{App, Shared},
    },
};

/// Most secrets one job may ask for.
pub const MAX_PER_JOB: usize = 8;

/// Words in lower case, digits and underscores, starting with a letter: `pg_password`. It becomes `LOAMZ_SECRET_PG_PASSWORD`.
#[must_use]
pub fn valid_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_ascii_lowercase())
        && name.len() <= 64
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

/// The environment variable a secret is given as.
#[must_use]
pub fn env_name(name: &str) -> String {
    format!("LOAMZ_SECRET_{}", name.to_ascii_uppercase())
}

fn path_of(workspace: &str, name: &str) -> String {
    format!("run-secrets/{workspace}/{name}")
}

async fn admin(
    app: &App,
    identity: &Identity,
    workspace: &str,
    action: &'static str,
) -> Result<String> {
    let (w, standing) = open(app, identity, workspace).await?;
    // A token that is not a person's own session (an editor, a service principal) cannot change what jobs are trusted with.
    if !standing.is_admin() || identity.confined_to.is_some() || identity.scope.is_some() {
        return Err(deny(app, identity, &w, action).await);
    }
    Ok(w.org_id)
}

/// The names of the workspace's secrets (never values).
///
/// # Errors
/// Not a member of the workspace.
pub async fn names(app: &App, identity: &Identity, workspace: &str) -> Result<Vec<(String, i64)>> {
    open(app, identity, workspace).await?;
    let rows = sqlx::query(
        "SELECT name, created_ms FROM run_secrets WHERE workspace_id = $1 ORDER BY name",
    )
    .bind(workspace)
    .fetch_all(app.db.pool())
    .await?;
    rows.iter()
        .map(|r| Ok((r.try_get("name")?, r.try_get("created_ms")?)))
        .collect()
}

/// Saves or replaces a secret.
///
/// # Errors
/// Not an admin, the name or value is not valid, or the vault is unavailable.
pub async fn save(
    app: &App,
    identity: &Identity,
    workspace: &str,
    name: &str,
    value: &str,
) -> Result<()> {
    let org = admin(app, identity, workspace, "save a secret for jobs").await?;
    if !valid_name(name) {
        return Err(Error::Invalid(
            "a secret's name is lower-case words, digits and underscores, starting with a letter, up to 64".into(),
        ));
    }
    if value.is_empty() || value.len() > 8192 {
        return Err(Error::Invalid("the value is 1 to 8192 characters".into()));
    }
    let vault = app
        .vault
        .as_deref()
        .ok_or_else(|| Error::Unavailable("vault unavailable".into()))?;
    let path = path_of(workspace, name);
    let version = vault
        .write_version(&path, &json!({"value": value}))
        .await
        .map_err(|_| Error::Unavailable("vault unavailable".into()))?;
    let mut uow = Uow::begin(app).await?;
    sqlx::query("DELETE FROM run_secrets WHERE workspace_id = $1 AND name = $2")
        .bind(workspace)
        .bind(name)
        .execute(&mut *uow.tx)
        .await?;
    sqlx::query("INSERT INTO run_secrets (workspace_id, name, secret_path, secret_version, created_by, created_ms) VALUES ($1,$2,$3,$4,$5,$6)")
        .bind(workspace)
        .bind(name)
        .bind(&path)
        .bind(version)
        .bind(format!("user:{}", identity.subject))
        .bind(now_ms())
        .execute(&mut *uow.tx)
        .await?;
    uow.audit(
        &org,
        &Who::of(identity),
        "workspace.run-secret.save",
        name,
        "ok",
    )
    .await?;
    uow.commit().await?;
    if version > 1 {
        let old: Vec<i64> = (1..version).collect();
        let _ = vault.destroy_versions(&path, &old).await;
    }
    Ok(())
}

/// Removes a secret.
///
/// # Errors
/// Not an admin, or there is no such secret.
pub async fn remove(app: &App, identity: &Identity, workspace: &str, name: &str) -> Result<()> {
    let org = admin(app, identity, workspace, "remove a secret for jobs").await?;
    let mut uow = Uow::begin(app).await?;
    let gone = sqlx::query("DELETE FROM run_secrets WHERE workspace_id = $1 AND name = $2")
        .bind(workspace)
        .bind(name)
        .execute(&mut *uow.tx)
        .await?
        .rows_affected();
    if gone == 0 {
        return Err(Error::NotFound("not found".into()));
    }
    uow.audit(
        &org,
        &Who::of(identity),
        "workspace.run-secret.remove",
        name,
        "ok",
    )
    .await?;
    uow.commit().await?;
    if let Some(vault) = app.vault.as_deref() {
        let _ = vault.destroy_path(&path_of(workspace, name)).await;
    }
    Ok(())
}

/// Checks that every name a job asks for exists in its workspace (said plainly, so a typo is found when submitting, not when running).
///
/// # Errors
/// Too many names, or one that does not exist.
pub async fn check_names(app: &App, workspace: &str, wanted: &[String]) -> Result<()> {
    if wanted.len() > MAX_PER_JOB {
        return Err(Error::Invalid(format!(
            "a job asks for at most {MAX_PER_JOB} secrets"
        )));
    }
    for name in wanted {
        let found: Option<String> = sqlx::query_scalar(
            "SELECT name FROM run_secrets WHERE workspace_id = $1 AND name = $2",
        )
        .bind(workspace)
        .bind(name)
        .fetch_optional(app.db.pool())
        .await?;
        if found.is_none() {
            return Err(Error::Invalid(format!(
                "this workspace has no secret named {name}"
            )));
        }
    }
    Ok(())
}

/// The values for a run that is starting: environment variable name to value. Read from the vault now; never stored.
///
/// # Errors
/// A secret was removed since the job was submitted, or the vault could not be reached.
pub async fn values(
    app: &App,
    workspace: &str,
    wanted: &[String],
) -> Result<BTreeMap<String, String>> {
    let mut out = BTreeMap::new();
    if wanted.is_empty() {
        return Ok(out);
    }
    let vault = app
        .vault
        .as_deref()
        .ok_or_else(|| Error::Unavailable("vault unavailable".into()))?;
    for name in wanted {
        let row = sqlx::query("SELECT secret_path, secret_version FROM run_secrets WHERE workspace_id = $1 AND name = $2")
            .bind(workspace)
            .bind(name)
            .fetch_optional(app.db.pool())
            .await?
            .ok_or_else(|| Error::Invalid(format!("the secret {name} was removed before this run started")))?;
        let secret = vault
            .read_version(
                &row.try_get::<String, _>("secret_path")?,
                row.try_get("secret_version")?,
            )
            .await
            .map_err(|_| Error::Unavailable("vault unavailable".into()))?;
        let value = secret
            .get("value")
            .and_then(Value::as_str)
            .ok_or_else(|| Error::Unavailable("vault unavailable".into()))?;
        out.insert(env_name(name), value.to_owned());
    }
    Ok(out)
}

#[derive(Deserialize, ToSchema)]
struct RunSecretValue {
    #[schema(write_only)]
    value: String,
}

#[derive(Serialize, ToSchema)]
struct RunSecret {
    name: String,
    created_ms: i64,
}

#[derive(Serialize, ToSchema)]
struct RunSecrets {
    items: Vec<RunSecret>,
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/run-secrets", operation_id = "secrets_list_names", tag = "secrets", params(("ws" = String, Path, description = "A workspace id.")),
    summary = "The names of the workspace's secrets for jobs (never values). Members.",
    responses((status = 200, description = "OK", body = RunSecrets), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"))
)]
async fn list_names(State(app): State<Shared>, c: WsCtx) -> Result<Json<RunSecrets>> {
    let items = names(&app, &c.identity, &c.workspace.id)
        .await?
        .into_iter()
        .map(|(name, created_ms)| RunSecret { name, created_ms })
        .collect();
    Ok(Json(RunSecrets { items }))
}

fn name_param(c: &WsCtx) -> Result<String> {
    c.params
        .get("name")
        .cloned()
        .ok_or_else(|| Error::Internal("the route has no name".into()))
}

#[utoipa::path(
    put, path = "/api/v1/workspaces/{ws}/run-secrets/{name}", operation_id = "secrets_put_secret", tag = "secrets", params(("ws" = String, Path, description = "A workspace id."), ("name" = String, Path, description = "A secret's name, lower-case words, digits and underscores.")), request_body = RunSecretValue,
    summary = "Save or replace a secret for jobs (body `value`). Workspace admins, in their own session.",
    description = "Write-only. A job that names it in `secrets` is handed the value as the environment variable `LOAMZ_SECRET_<NAME>` when it starts, and the machine scrubs the value from the output it reports. The value is in the vault, never in a run's record.",
    responses((status = 204, description = "Saved"), (status = 400, description = "The request is not valid.", body = Problem, content_type = "application/problem+json"), (status = 403, description = "The caller lacks permission.", body = Problem, content_type = "application/problem+json"), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"))
)]
async fn put_secret(State(app): State<Shared>, c: WsCtx, body: Bytes) -> Result<StatusCode> {
    let req: RunSecretValue = body_json(&body)?;
    save(
        &app,
        &c.identity,
        &c.workspace.id,
        &name_param(&c)?,
        &req.value,
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    delete, path = "/api/v1/workspaces/{ws}/run-secrets/{name}", operation_id = "secrets_delete_secret", tag = "secrets", params(("ws" = String, Path, description = "A workspace id."), ("name" = String, Path, description = "A secret's name, lower-case words, digits and underscores.")),
    summary = "Remove a secret. Workspace admins, in their own session.",
    responses((status = 204, description = "Removed"), (status = 403, description = "The caller lacks permission.", body = Problem, content_type = "application/problem+json"), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"))
)]
async fn delete_secret(State(app): State<Shared>, c: WsCtx) -> Result<StatusCode> {
    remove(&app, &c.identity, &c.workspace.id, &name_param(&c)?).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[must_use]
pub fn routes() -> Routes {
    Routes::new()
        .get("/api/v1/workspaces/{ws}/run-secrets", list_names)
        .put("/api/v1/workspaces/{ws}/run-secrets/{name}", put_secret)
        .delete("/api/v1/workspaces/{ws}/run-secrets/{name}", delete_secret)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_plain_and_become_environment_variables() {
        assert!(valid_name("pg_password") && valid_name("a1"));
        for bad in ["", "Pg", "1a", "a-b", "a b", "_a", &"a".repeat(65)] {
            assert!(!valid_name(bad), "{bad}");
        }
        assert_eq!(env_name("pg_password"), "LOAMZ_SECRET_PG_PASSWORD");
    }
}

/// This area's part of the `OpenAPI` document.
#[derive(OpenApi)]
#[openapi(
    paths(list_names, put_secret, delete_secret),
    components(schemas(Problem))
)]
pub struct Doc;
