//! Who may use which gateway endpoint (proposal 0015). Written by workspace admins, kept here, and synced to `MLflow` as `USE` on the endpoint's
//! generated id (`native::wanted_grants`): `MLflow` then enforces it on every call, and this table says what the console shows.

use sqlx::Row;

use crate::{
    governance::{context::WsCtx, workspaces},
    kernel::{error::Result, now_ms, state::App},
};

/// The principals (`user:<id>`, `group:<name>`) allowed to use an endpoint.
///
/// # Errors
/// A database failure.
pub async fn principals(app: &App, workspace: &str, endpoint: &str) -> Result<Vec<String>> {
    let rows = sqlx::query(
        "SELECT principal FROM gateway_access WHERE workspace_id = $1 AND endpoint_id = $2 ORDER BY principal",
    )
    .bind(workspace)
    .bind(endpoint)
    .fetch_all(app.db.pool())
    .await?;
    rows.iter()
        .map(|r| r.try_get("principal").map_err(Into::into))
        .collect()
}

/// Replaces the list, in one transaction.
///
/// # Errors
/// A database failure.
pub async fn replace(
    app: &App,
    workspace: &str,
    endpoint: &str,
    principals: &[String],
    by: &str,
) -> Result<()> {
    let mut tx = app.db.pool().begin().await?;
    sqlx::query("DELETE FROM gateway_access WHERE workspace_id = $1 AND endpoint_id = $2")
        .bind(workspace)
        .bind(endpoint)
        .execute(&mut *tx)
        .await?;
    for p in principals {
        sqlx::query("INSERT INTO gateway_access (workspace_id, endpoint_id, principal, granted_by, created_ms) VALUES ($1, $2, $3, $4, $5)")
            .bind(workspace)
            .bind(endpoint)
            .bind(p)
            .bind(by)
            .bind(now_ms())
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(())
}

/// Forgets an endpoint (when it is deleted).
///
/// # Errors
/// A database failure.
pub async fn forget(app: &App, workspace: &str, endpoint: &str) -> Result<()> {
    for table in ["gateway_access", "gateway_endpoint_meta"] {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "DELETE FROM {table} WHERE workspace_id = $1 AND endpoint_id = $2"
        )))
        .bind(workspace)
        .bind(endpoint)
        .execute(app.db.pool())
        .await?;
    }
    Ok(())
}

/// The endpoints (ids) the caller may use through an access entry: theirs, or a group of theirs. Workspace admins use all of them and are not listed here.
///
/// # Errors
/// A database failure.
pub async fn usable_by(app: &App, c: &WsCtx) -> Result<Vec<String>> {
    let mut out = Vec::new();
    for principal in c.identity.principals() {
        let rows = sqlx::query(
            "SELECT endpoint_id FROM gateway_access WHERE workspace_id = $1 AND principal = $2",
        )
        .bind(&c.workspace.id)
        .bind(&principal)
        .fetch_all(app.db.pool())
        .await?;
        for r in &rows {
            out.push(r.try_get::<String, _>("endpoint_id")?);
        }
    }
    out.sort();
    out.dedup();
    Ok(out)
}

/// Of these endpoints (ids), the ones every side of the request may use: "the pair gets what both may do" (`kernel/authz.rs`). A side that is
/// an admin of the workspace may use all; any other side only those its principals were given. With no agent acting there is one side.
///
/// # Errors
/// A database failure.
pub async fn usable_by_sides(app: &App, c: &WsCtx, all: &[String]) -> Result<Vec<String>> {
    let admins = workspaces::service::admin_sides(app, &c.workspace.id, &c.sides).await?;
    let mut out = all.to_vec();
    for (side, admin) in c.sides.iter().zip(admins) {
        if admin {
            continue;
        }
        let mut listed: Vec<String> = Vec::new();
        for principal in &side.principals {
            let rows = sqlx::query(
                "SELECT endpoint_id FROM gateway_access WHERE workspace_id = $1 AND principal = $2",
            )
            .bind(&c.workspace.id)
            .bind(principal)
            .fetch_all(app.db.pool())
            .await?;
            for r in &rows {
                listed.push(r.try_get::<String, _>("endpoint_id")?);
            }
        }
        out.retain(|id| listed.contains(id));
    }
    Ok(out)
}

/// What an endpoint says about itself that `MLflow` does not keep: a description and what it is for.
///
/// # Errors
/// A database failure.
pub async fn set_meta(
    app: &App,
    workspace: &str,
    endpoint: &str,
    description: &str,
    kind: &str,
    by: &str,
) -> Result<()> {
    sqlx::query("INSERT INTO gateway_endpoint_meta (workspace_id, endpoint_id, description, kind, created_by) VALUES ($1, $2, $3, $4, $5)")
        .bind(workspace)
        .bind(endpoint)
        .bind(description)
        .bind(kind)
        .bind(by)
        .execute(app.db.pool())
        .await?;
    Ok(())
}

/// `(description, kind)` of an endpoint, if we made it.
///
/// # Errors
/// A database failure.
pub async fn meta(app: &App, workspace: &str, endpoint: &str) -> Result<Option<(String, String)>> {
    let row = sqlx::query("SELECT description, kind FROM gateway_endpoint_meta WHERE workspace_id = $1 AND endpoint_id = $2")
        .bind(workspace)
        .bind(endpoint)
        .fetch_optional(app.db.pool())
        .await?;
    row.map(|r| Ok((r.try_get("description")?, r.try_get("kind")?)))
        .transpose()
}
