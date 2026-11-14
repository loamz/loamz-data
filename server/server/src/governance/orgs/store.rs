use sqlx::{Any, Executor, Row};

use super::model::{Entitlements, Org};
use crate::kernel::error::{Error, Result};

fn org(r: &sqlx::any::AnyRow) -> std::result::Result<Org, sqlx::Error> {
    Ok(Org {
        id: r.try_get("id")?,
        kind: r.try_get("kind")?,
        alias: r.try_get("alias")?,
        created_ms: r.try_get("created_ms")?,
        suspended: r.try_get::<i64, _>("suspended")? != 0,
    })
}

pub async fn get<'e, E: Executor<'e, Database = Any>>(e: E, id: &str) -> Result<Option<Org>> {
    let r = sqlx::query("SELECT id, kind, alias, created_ms, suspended FROM orgs WHERE id = $1")
        .bind(id)
        .fetch_optional(e)
        .await?;
    Ok(r.as_ref().map(org).transpose()?)
}

pub async fn insert<'e, E: Executor<'e, Database = Any>>(
    e: E,
    o: &Org,
    created_by: &str,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO orgs (id, kind, alias, created_by, created_ms, suspended) VALUES ($1,$2,$3,$4,$5,0)",
    )
    .bind(&o.id)
    .bind(&o.kind)
    .bind(&o.alias)
    .bind(created_by)
    .bind(o.created_ms)
    .execute(e)
    .await?;
    Ok(())
}

pub async fn set_suspended(
    c: &mut sqlx::AnyConnection,
    org: &str,
    suspended: bool,
    now: i64,
) -> Result<bool> {
    let value = i64::from(suspended);
    let changed = sqlx::query("UPDATE orgs SET suspended = $2 WHERE id = $1 AND suspended <> $2")
        .bind(org)
        .bind(value)
        .execute(&mut *c)
        .await?
        .rows_affected()
        > 0;
    if changed && suspended {
        sqlx::query("UPDATE runs SET state = 'cancelled', error = 'organization suspended', finished_ms = $2 WHERE org_id = $1 AND state = 'queued'")
            .bind(org)
            .bind(now)
            .execute(&mut *c)
            .await?;
        sqlx::query("UPDATE runs SET cancel = 1 WHERE org_id = $1 AND state = 'running'")
            .bind(org)
            .execute(&mut *c)
            .await?;
    }
    Ok(changed)
}

pub async fn entitlements<'e, E: Executor<'e, Database = Any>>(
    e: E,
    org: &str,
) -> Result<Entitlements> {
    let rows = sqlx::query("SELECT kind, value FROM org_quotas WHERE org_id = $1")
        .bind(org)
        .fetch_all(e)
        .await?;
    let mut limits = Entitlements::default();
    for row in rows {
        let kind: String = row.try_get("kind")?;
        let value: i64 = row.try_get("value")?;
        match kind.as_str() {
            "active_runs" => limits.max_active_runs = Some(value),
            "storage_locations" => limits.max_storage_locations = Some(value),
            "service_principals" => limits.max_service_principals = Some(value),
            "workspaces" => limits.max_workspaces = Some(value),
            _ => return Err(Error::Internal("unknown account entitlement".into())),
        }
    }
    Ok(limits)
}

pub async fn set_entitlements(
    c: &mut sqlx::AnyConnection,
    org: &str,
    limits: &Entitlements,
) -> Result<()> {
    for (kind, value) in [
        ("active_runs", limits.max_active_runs),
        ("storage_locations", limits.max_storage_locations),
        ("service_principals", limits.max_service_principals),
        ("workspaces", limits.max_workspaces),
    ] {
        if let Some(value) = value {
            sqlx::query("INSERT INTO org_quotas (org_id, kind, value) VALUES ($1,$2,$3) ON CONFLICT (org_id, kind) DO UPDATE SET value = excluded.value")
                .bind(org)
                .bind(kind)
                .bind(value)
                .execute(&mut *c)
                .await?;
        } else {
            sqlx::query("DELETE FROM org_quotas WHERE org_id = $1 AND kind = $2")
                .bind(org)
                .bind(kind)
                .execute(&mut *c)
                .await?;
        }
    }
    Ok(())
}

/// Locks the organization and refuses a create once its account-wide cap is reached.
pub async fn check_resource_cap(c: &mut sqlx::AnyConnection, org: &str, kind: &str) -> Result<()> {
    sqlx::query("UPDATE orgs SET id = id WHERE id = $1")
        .bind(org)
        .execute(&mut *c)
        .await?;
    let suspended: i64 = sqlx::query_scalar("SELECT suspended FROM orgs WHERE id = $1")
        .bind(org)
        .fetch_one(&mut *c)
        .await?;
    if suspended != 0 {
        return Err(Error::Unavailable("this organization is suspended".into()));
    }
    let count_sql = match kind {
        "workspaces" => "SELECT COUNT(*) FROM workspaces WHERE org_id = $1",
        "storage_locations" => "SELECT COUNT(*) FROM storage_locations WHERE org_id = $1",
        "service_principals" => "SELECT COUNT(*) FROM service_principals WHERE org_id = $1",
        _ => return Err(Error::Internal("unknown account entitlement".into())),
    };
    let count: i64 = sqlx::query_scalar(count_sql)
        .bind(org)
        .fetch_one(&mut *c)
        .await?;
    let cap: Option<i64> =
        sqlx::query_scalar("SELECT value FROM org_quotas WHERE org_id = $1 AND kind = $2")
            .bind(org)
            .bind(kind)
            .fetch_optional(&mut *c)
            .await?;
    if cap.is_some_and(|cap| count >= cap) {
        return Err(Error::Conflict(format!(
            "the account has reached its {kind} limit"
        )));
    }
    Ok(())
}

pub async fn admins<'e, E: Executor<'e, Database = Any>>(e: E, org: &str) -> Result<Vec<String>> {
    let rows =
        sqlx::query("SELECT principal FROM account_admins WHERE org_id = $1 ORDER BY principal")
            .bind(org)
            .fetch_all(e)
            .await?;
    rows.iter()
        .map(|r| r.try_get("principal"))
        .collect::<std::result::Result<_, _>>()
        .map_err(Into::into)
}

pub async fn add_admin<'e, E: Executor<'e, Database = Any>>(
    e: E,
    org: &str,
    principal: &str,
    by: &str,
    at: i64,
) -> Result<()> {
    sqlx::query("INSERT INTO account_admins (org_id, principal, added_by, created_ms) VALUES ($1,$2,$3,$4) ON CONFLICT (org_id, principal) DO NOTHING")
        .bind(org)
        .bind(principal)
        .bind(by)
        .bind(at)
        .execute(e)
        .await?;
    Ok(())
}

pub async fn remove_admin<'e, E: Executor<'e, Database = Any>>(
    e: E,
    org: &str,
    principal: &str,
) -> Result<u64> {
    Ok(
        sqlx::query("DELETE FROM account_admins WHERE org_id = $1 AND principal = $2")
            .bind(org)
            .bind(principal)
            .execute(e)
            .await?
            .rows_affected(),
    )
}

pub async fn erasing<'e, E: Executor<'e, Database = Any>>(
    e: E,
    org: &str,
    principal: &str,
) -> Result<bool> {
    Ok(sqlx::query(
        "SELECT id FROM tasks WHERE org_id = $1 AND kind = 'erase' AND subject = $2 AND state = 'pending'",
    )
    .bind(org)
    .bind(principal)
    .fetch_optional(e)
    .await?
    .is_some())
}
