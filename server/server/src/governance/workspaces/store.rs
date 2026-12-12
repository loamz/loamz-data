use sqlx::{Any, Executor, Row};

use super::model::{EditorSession, EditorTokenRow, Member, Role, ServicePrincipal, Workspace};
use crate::kernel::error::{Error, Result};

fn ws(r: &sqlx::any::AnyRow) -> std::result::Result<Workspace, sqlx::Error> {
    Ok(Workspace {
        id: r.try_get("id")?,
        org_id: r.try_get("org_id")?,
        name: r.try_get("name")?,
        created_ms: r.try_get("created_ms")?,
    })
}

pub async fn insert<'e, E: Executor<'e, Database = Any>>(
    e: E,
    w: &Workspace,
    by: &str,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO workspaces (id, org_id, name, created_by, created_ms) VALUES ($1,$2,$3,$4,$5)",
    )
    .bind(&w.id)
    .bind(&w.org_id)
    .bind(&w.name)
    .bind(by)
    .bind(w.created_ms)
    .execute(e)
    .await?;
    Ok(())
}

pub async fn provision_system(c: &mut sqlx::AnyConnection, w: &Workspace) -> Result<()> {
    let id = format!("system-{}", w.id);
    sqlx::query(
        "INSERT INTO securables (id, org_id, workspace_id, folder, kind, parent_id, name, owner,
          classification, placement, consistency, state, created_ms, metadata)
         VALUES ($1, $2, $3, $4, 'catalog', '', 'system', $5, 'normal', 'local', 'transaction', 'active', $6, '')",
    )
    .bind(&id).bind(&w.org_id).bind(&w.id).bind(format!("{}/{}", w.id, id))
    .bind(format!("system:{}", w.id)).bind(w.created_ms)
    .execute(&mut *c).await?;
    sqlx::query("INSERT INTO system_exports (workspace_id) VALUES ($1)")
        .bind(&w.id)
        .execute(c)
        .await?;
    Ok(())
}

pub async fn get<'e, E: Executor<'e, Database = Any>>(e: E, id: &str) -> Result<Option<Workspace>> {
    let r = sqlx::query("SELECT id, org_id, name, created_ms FROM workspaces WHERE id = $1")
        .bind(id)
        .fetch_optional(e)
        .await?;
    Ok(r.as_ref().map(ws).transpose()?)
}

pub async fn in_org<'e, E: Executor<'e, Database = Any>>(
    e: E,
    org: &str,
) -> Result<Vec<Workspace>> {
    let rows = sqlx::query(
        "SELECT id, org_id, name, created_ms FROM workspaces WHERE org_id = $1 ORDER BY name",
    )
    .bind(org)
    .fetch_all(e)
    .await?;
    rows.iter()
        .map(ws)
        .collect::<std::result::Result<_, _>>()
        .map_err(Into::into)
}

pub async fn name_taken<'e, E: Executor<'e, Database = Any>>(
    e: E,
    org: &str,
    name: &str,
) -> Result<bool> {
    Ok(
        sqlx::query("SELECT id FROM workspaces WHERE org_id = $1 AND name = $2")
            .bind(org)
            .bind(name)
            .fetch_optional(e)
            .await?
            .is_some(),
    )
}

pub async fn rename<'e, E: Executor<'e, Database = Any>>(e: E, id: &str, name: &str) -> Result<()> {
    sqlx::query("UPDATE workspaces SET name = $2 WHERE id = $1")
        .bind(id)
        .bind(name)
        .execute(e)
        .await?;
    Ok(())
}

/// A workspace with storage settings must retain its custody and location records.
pub async fn has_storage(c: &mut sqlx::AnyConnection, workspace: &str) -> Result<bool> {
    Ok(sqlx::query("SELECT id FROM storage_credentials WHERE workspace_id = $1 UNION ALL SELECT id FROM storage_locations WHERE workspace_id = $1 LIMIT 1")
        .bind(workspace).fetch_optional(&mut *c).await?.is_some())
}

/// Removes a workspace and everything that hangs on it (members, entitlements, tokens, sessions).
pub async fn delete(c: &mut sqlx::AnyConnection, id: &str) -> Result<()> {
    for table in [
        "workspace_members",
        "entitlements",
        "service_principals",
        "workspace_quotas",
        "workspace_events",
        "editor_tokens",
        "editor_sessions",
        "git_credentials",
        "run_secrets",
        "mlflow_ui_sessions",
        "mlflow_ui_tickets",
    ] {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "DELETE FROM {table} WHERE workspace_id = $1"
        )))
        .bind(id)
        .execute(&mut *c)
        .await?;
    }
    sqlx::query("DELETE FROM workspaces WHERE id = $1")
        .bind(id)
        .execute(&mut *c)
        .await?;
    Ok(())
}

pub async fn members<'e, E: Executor<'e, Database = Any>>(e: E, id: &str) -> Result<Vec<Member>> {
    let rows = sqlx::query(
        "SELECT principal, role FROM workspace_members WHERE workspace_id = $1 ORDER BY principal",
    )
    .bind(id)
    .fetch_all(e)
    .await?;
    rows.iter()
        .map(|r| {
            let role: String = r.try_get("role")?;
            Ok(Member {
                principal: r.try_get("principal")?,
                role: Role::parse(&role)
                    .ok_or_else(|| Error::Internal(format!("unknown workspace role {role}")))?,
            })
        })
        .collect()
}

pub async fn put_member<'e, E: Executor<'e, Database = Any>>(
    e: E,
    id: &str,
    principal: &str,
    role: Role,
    at: i64,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO workspace_members (workspace_id, principal, role, created_ms) VALUES ($1,$2,$3,$4) \
         ON CONFLICT (workspace_id, principal) DO UPDATE SET role = excluded.role",
    )
    .bind(id)
    .bind(principal)
    .bind(role.as_str())
    .bind(at)
    .execute(e)
    .await?;
    Ok(())
}

pub async fn remove_member(c: &mut sqlx::AnyConnection, id: &str, principal: &str) -> Result<u64> {
    sqlx::query("DELETE FROM entitlements WHERE workspace_id = $1 AND principal = $2")
        .bind(id)
        .bind(principal)
        .execute(&mut *c)
        .await?;
    Ok(
        sqlx::query("DELETE FROM workspace_members WHERE workspace_id = $1 AND principal = $2")
            .bind(id)
            .bind(principal)
            .execute(&mut *c)
            .await?
            .rows_affected(),
    )
}

pub async fn entitlements<'e, E: Executor<'e, Database = Any>>(
    e: E,
    id: &str,
) -> Result<Vec<(String, String)>> {
    let rows = sqlx::query("SELECT principal, entitlement FROM entitlements WHERE workspace_id = $1 ORDER BY principal, entitlement").bind(id).fetch_all(e).await?;
    rows.iter()
        .map(|r| Ok((r.try_get("principal")?, r.try_get("entitlement")?)))
        .collect::<std::result::Result<_, sqlx::Error>>()
        .map_err(Into::into)
}

pub async fn put_entitlement<'e, E: Executor<'e, Database = Any>>(
    e: E,
    id: &str,
    principal: &str,
    entitlement: &str,
) -> Result<()> {
    sqlx::query("INSERT INTO entitlements (workspace_id, principal, entitlement) VALUES ($1,$2,$3) ON CONFLICT (workspace_id, principal, entitlement) DO NOTHING").bind(id).bind(principal).bind(entitlement).execute(e).await?;
    Ok(())
}

pub async fn remove_entitlement<'e, E: Executor<'e, Database = Any>>(
    e: E,
    id: &str,
    principal: &str,
    entitlement: &str,
) -> Result<u64> {
    Ok(sqlx::query(
        "DELETE FROM entitlements WHERE workspace_id = $1 AND principal = $2 AND entitlement = $3",
    )
    .bind(id)
    .bind(principal)
    .bind(entitlement)
    .execute(e)
    .await?
    .rows_affected())
}

/// Used when a person is erased: takes them out of every workspace of the organization.
pub async fn forget_principal(
    c: &mut sqlx::AnyConnection,
    org: &str,
    principal: &str,
) -> Result<()> {
    for table in ["workspace_members", "entitlements"] {
        sqlx::query(sqlx::AssertSqlSafe(format!("DELETE FROM {table} WHERE principal = $1 AND workspace_id IN (SELECT id FROM workspaces WHERE org_id = $2)"))).bind(principal).bind(org).execute(&mut *c).await?;
    }
    Ok(())
}

/// How many assignments a principal still has in the organization (the erase check).
pub async fn count_assignments<'e, E: Executor<'e, Database = Any>>(
    e: E,
    org: &str,
    principal: &str,
) -> Result<i64> {
    let r = sqlx::query("SELECT COUNT(*) AS n FROM workspace_members WHERE principal = $1 AND workspace_id IN (SELECT id FROM workspaces WHERE org_id = $2)").bind(principal).bind(org).fetch_one(e).await?;
    Ok(r.try_get("n")?)
}

const SP_COLUMNS: &str = "id, org_id, workspace_id, name, created_by, created_ms";

fn service_principal(r: &sqlx::any::AnyRow) -> Result<ServicePrincipal> {
    Ok(ServicePrincipal {
        id: r.try_get("id")?,
        org_id: r.try_get("org_id")?,
        workspace_id: r.try_get("workspace_id")?,
        name: r.try_get("name")?,
        created_by: r.try_get("created_by")?,
        created_ms: r.try_get("created_ms")?,
    })
}

pub async fn insert_service_principal<'e, E: Executor<'e, Database = Any>>(
    e: E,
    sp: &ServicePrincipal,
    secret_hash: &str,
) -> Result<()> {
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "INSERT INTO service_principals ({SP_COLUMNS}, secret_hash) VALUES ($1,$2,$3,$4,$5,$6,$7)"
    )))
    .bind(&sp.id)
    .bind(&sp.org_id)
    .bind(&sp.workspace_id)
    .bind(&sp.name)
    .bind(&sp.created_by)
    .bind(sp.created_ms)
    .bind(secret_hash)
    .execute(e)
    .await?;
    Ok(())
}

pub async fn service_principals<'e, E: Executor<'e, Database = Any>>(
    e: E,
    workspace: &str,
) -> Result<Vec<ServicePrincipal>> {
    let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT {SP_COLUMNS} FROM service_principals WHERE workspace_id = $1 ORDER BY name"
    )))
    .bind(workspace)
    .fetch_all(e)
    .await?;
    rows.iter().map(service_principal).collect()
}

/// The service principal whose token has this hash.
pub async fn service_principal_by_secret<'e, E: Executor<'e, Database = Any>>(
    e: E,
    secret_hash: &str,
) -> Result<Option<ServicePrincipal>> {
    let r = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT {SP_COLUMNS} FROM service_principals WHERE secret_hash = $1"
    )))
    .bind(secret_hash)
    .fetch_optional(e)
    .await?;
    r.as_ref().map(service_principal).transpose()
}

pub async fn service_principal_name_taken<'e, E: Executor<'e, Database = Any>>(
    e: E,
    workspace: &str,
    name: &str,
) -> Result<bool> {
    Ok(
        sqlx::query("SELECT id FROM service_principals WHERE workspace_id = $1 AND name = $2")
            .bind(workspace)
            .bind(name)
            .fetch_optional(e)
            .await?
            .is_some(),
    )
}

pub async fn set_service_principal_secret<'e, E: Executor<'e, Database = Any>>(
    e: E,
    workspace: &str,
    id: &str,
    secret_hash: &str,
) -> Result<u64> {
    Ok(sqlx::query(
        "UPDATE service_principals SET secret_hash = $3 WHERE workspace_id = $1 AND id = $2",
    )
    .bind(workspace)
    .bind(id)
    .bind(secret_hash)
    .execute(e)
    .await?
    .rows_affected())
}

// ---- code editors (proposal 0010) ----

const SESSION_COLUMNS: &str =
    "id_hash, org_id, workspace_id, person, identity, created_ms, expires_ms, last_seen_ms";

fn editor_session(r: &sqlx::any::AnyRow) -> Result<EditorSession> {
    Ok(EditorSession {
        id_hash: r.try_get("id_hash")?,
        org_id: r.try_get("org_id")?,
        workspace_id: r.try_get("workspace_id")?,
        person: r.try_get("person")?,
        identity: r.try_get("identity")?,
        created_ms: r.try_get("created_ms")?,
        expires_ms: r.try_get("expires_ms")?,
        last_seen_ms: r.try_get("last_seen_ms")?,
    })
}

/// Ends a person's session in a workspace, and its tokens. Returns how many sessions there were (0 or 1).
pub async fn delete_editor_sessions_of(
    c: &mut sqlx::AnyConnection,
    workspace: &str,
    person: &str,
) -> Result<u64> {
    sqlx::query(
        "DELETE FROM editor_tokens WHERE session_hash IN (SELECT id_hash FROM editor_sessions WHERE workspace_id = $1 AND person = $2)",
    )
    .bind(workspace)
    .bind(person)
    .execute(&mut *c)
    .await?;
    Ok(
        sqlx::query("DELETE FROM editor_sessions WHERE workspace_id = $1 AND person = $2")
            .bind(workspace)
            .bind(person)
            .execute(&mut *c)
            .await?
            .rows_affected(),
    )
}

/// Ends every session of a person, in every workspace (they were erased).
pub async fn delete_editor_sessions_of_person(
    c: &mut sqlx::AnyConnection,
    person: &str,
) -> Result<u64> {
    sqlx::query(
        "DELETE FROM editor_tokens WHERE session_hash IN (SELECT id_hash FROM editor_sessions WHERE person = $1)",
    )
    .bind(person)
    .execute(&mut *c)
    .await?;
    Ok(sqlx::query("DELETE FROM editor_sessions WHERE person = $1")
        .bind(person)
        .execute(&mut *c)
        .await?
        .rows_affected())
}

/// Ends one session by its hash, and its tokens.
pub async fn delete_editor_session(c: &mut sqlx::AnyConnection, id_hash: &str) -> Result<()> {
    sqlx::query("DELETE FROM editor_tokens WHERE session_hash = $1")
        .bind(id_hash)
        .execute(&mut *c)
        .await?;
    sqlx::query("DELETE FROM editor_sessions WHERE id_hash = $1")
        .bind(id_hash)
        .execute(&mut *c)
        .await?;
    Ok(())
}

pub async fn insert_editor_session(c: &mut sqlx::AnyConnection, s: &EditorSession) -> Result<()> {
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "INSERT INTO editor_sessions ({SESSION_COLUMNS}) VALUES ($1,$2,$3,$4,$5,$6,$7,$8)"
    )))
    .bind(&s.id_hash)
    .bind(&s.org_id)
    .bind(&s.workspace_id)
    .bind(&s.person)
    .bind(&s.identity)
    .bind(s.created_ms)
    .bind(s.expires_ms)
    .bind(s.last_seen_ms)
    .execute(&mut *c)
    .await?;
    Ok(())
}

pub async fn insert_editor_token(
    c: &mut sqlx::AnyConnection,
    token_hash: &str,
    session: &EditorSession,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO editor_tokens (token_hash, session_hash, org_id, workspace_id, expires_ms) VALUES ($1,$2,$3,$4,$5)",
    )
    .bind(token_hash)
    .bind(&session.id_hash)
    .bind(&session.org_id)
    .bind(&session.workspace_id)
    .bind(session.expires_ms)
    .execute(&mut *c)
    .await?;
    Ok(())
}

pub async fn editor_session_by_hash<'e, E: Executor<'e, Database = Any>>(
    e: E,
    id_hash: &str,
) -> Result<Option<EditorSession>> {
    let r = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT {SESSION_COLUMNS} FROM editor_sessions WHERE id_hash = $1"
    )))
    .bind(id_hash)
    .fetch_optional(e)
    .await?;
    r.as_ref().map(editor_session).transpose()
}

pub async fn touch_editor_session<'e, E: Executor<'e, Database = Any>>(
    e: E,
    id_hash: &str,
    now: i64,
) -> Result<()> {
    sqlx::query("UPDATE editor_sessions SET last_seen_ms = $1 WHERE id_hash = $2")
        .bind(now)
        .bind(id_hash)
        .execute(e)
        .await?;
    Ok(())
}

/// The token's row with its session's, by the token's hash.
pub async fn editor_token<'e, E: Executor<'e, Database = Any>>(
    e: E,
    token_hash: &str,
) -> Result<Option<EditorTokenRow>> {
    let r = sqlx::query(
        "SELECT t.org_id, t.workspace_id, t.expires_ms AS token_expires, s.identity, s.expires_ms AS session_expires FROM editor_tokens t JOIN editor_sessions s ON s.id_hash = t.session_hash WHERE t.token_hash = $1",
    )
    .bind(token_hash)
    .fetch_optional(e)
    .await?;
    Ok(match r {
        Some(r) => Some(EditorTokenRow {
            org_id: r.try_get("org_id")?,
            workspace_id: r.try_get("workspace_id")?,
            identity: r.try_get("identity")?,
            token_expires_ms: r.try_get("token_expires")?,
            session_expires_ms: r.try_get("session_expires")?,
        }),
        None => None,
    })
}

pub async fn delete_service_principal(
    c: &mut sqlx::AnyConnection,
    workspace: &str,
    id: &str,
) -> Result<u64> {
    Ok(
        sqlx::query("DELETE FROM service_principals WHERE workspace_id = $1 AND id = $2")
            .bind(workspace)
            .bind(id)
            .execute(&mut *c)
            .await?
            .rows_affected(),
    )
}

/// One saved git sign-in: where its token is in the vault.
pub struct GitCredential {
    pub host: String,
    pub username: String,
    pub secret_path: String,
    pub secret_version: i64,
    pub created_ms: i64,
}

const GIT_COLUMNS: &str = "host, username, secret_path, secret_version, created_ms";

fn git_credential(r: &sqlx::any::AnyRow) -> Result<GitCredential> {
    Ok(GitCredential {
        host: r.try_get("host")?,
        username: r.try_get("username")?,
        secret_path: r.try_get("secret_path")?,
        secret_version: r.try_get("secret_version")?,
        created_ms: r.try_get("created_ms")?,
    })
}

pub async fn git_credentials<'e, E: Executor<'e, Database = Any>>(
    e: E,
    person: &str,
    workspace: &str,
) -> Result<Vec<GitCredential>> {
    let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT {GIT_COLUMNS} FROM git_credentials WHERE person = $1 AND workspace_id = $2 ORDER BY host"
    )))
    .bind(person)
    .bind(workspace)
    .fetch_all(e)
    .await?;
    rows.iter().map(git_credential).collect()
}

pub async fn git_credential_of<'e, E: Executor<'e, Database = Any>>(
    e: E,
    person: &str,
    workspace: &str,
    host: &str,
) -> Result<Option<GitCredential>> {
    let row = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT {GIT_COLUMNS} FROM git_credentials WHERE person = $1 AND workspace_id = $2 AND host = $3"
    )))
    .bind(person)
    .bind(workspace)
    .bind(host)
    .fetch_optional(e)
    .await?;
    row.as_ref().map(git_credential).transpose()
}

pub async fn put_git_credential(
    c: &mut sqlx::AnyConnection,
    person: &str,
    workspace: &str,
    g: &GitCredential,
) -> Result<()> {
    sqlx::query(
        "DELETE FROM git_credentials WHERE person = $1 AND workspace_id = $2 AND host = $3",
    )
    .bind(person)
    .bind(workspace)
    .bind(&g.host)
    .execute(&mut *c)
    .await?;
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "INSERT INTO git_credentials (person, workspace_id, {GIT_COLUMNS}) VALUES ($1,$2,$3,$4,$5,$6,$7)"
    )))
    .bind(person)
    .bind(workspace)
    .bind(&g.host)
    .bind(&g.username)
    .bind(&g.secret_path)
    .bind(g.secret_version)
    .bind(g.created_ms)
    .execute(&mut *c)
    .await?;
    Ok(())
}

pub async fn delete_git_credential(
    c: &mut sqlx::AnyConnection,
    person: &str,
    workspace: &str,
    host: &str,
) -> Result<bool> {
    Ok(sqlx::query(
        "DELETE FROM git_credentials WHERE person = $1 AND workspace_id = $2 AND host = $3",
    )
    .bind(person)
    .bind(workspace)
    .bind(host)
    .execute(&mut *c)
    .await?
    .rows_affected()
        > 0)
}

/// Removes every git sign-in of a person (they were erased) and says where their tokens were, for the vault to destroy.
pub async fn delete_git_credentials_of_person(
    c: &mut sqlx::AnyConnection,
    person: &str,
) -> Result<Vec<String>> {
    let paths: Vec<String> =
        sqlx::query("SELECT secret_path FROM git_credentials WHERE person = $1")
            .bind(person)
            .fetch_all(&mut *c)
            .await?
            .iter()
            .map(|r| r.try_get("secret_path"))
            .collect::<std::result::Result<_, _>>()?;
    sqlx::query("DELETE FROM git_credentials WHERE person = $1")
        .bind(person)
        .execute(&mut *c)
        .await?;
    Ok(paths)
}

/// The sessions of `MLflow`'s framed screens: the same columns as an editor session, in a table of their own.
pub async fn insert_ui_session(c: &mut sqlx::AnyConnection, s: &EditorSession) -> Result<()> {
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "INSERT INTO mlflow_ui_sessions ({SESSION_COLUMNS}) VALUES ($1,$2,$3,$4,$5,$6,$7,$8)"
    )))
    .bind(&s.id_hash)
    .bind(&s.org_id)
    .bind(&s.workspace_id)
    .bind(&s.person)
    .bind(&s.identity)
    .bind(s.created_ms)
    .bind(s.expires_ms)
    .bind(s.last_seen_ms)
    .execute(&mut *c)
    .await?;
    Ok(())
}

pub async fn ui_session_by_hash<'e, E: Executor<'e, Database = Any>>(
    e: E,
    id_hash: &str,
) -> Result<Option<EditorSession>> {
    let r = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT {SESSION_COLUMNS} FROM mlflow_ui_sessions WHERE id_hash = $1"
    )))
    .bind(id_hash)
    .fetch_optional(e)
    .await?;
    r.as_ref().map(editor_session).transpose()
}

/// Forgets sessions and tool tokens that have ended.
pub async fn purge_ui_sessions(c: &mut sqlx::AnyConnection, now: i64) -> Result<()> {
    sqlx::query("DELETE FROM mlflow_ui_sessions WHERE expires_ms < $1")
        .bind(now)
        .execute(&mut *c)
        .await?;
    Ok(())
}

pub async fn delete_ui_session(c: &mut sqlx::AnyConnection, id_hash: &str) -> Result<()> {
    sqlx::query("DELETE FROM mlflow_ui_sessions WHERE id_hash = $1")
        .bind(id_hash)
        .execute(&mut *c)
        .await?;
    Ok(())
}

pub async fn delete_ui_sessions_of(
    c: &mut sqlx::AnyConnection,
    workspace: &str,
    person: &str,
) -> Result<u64> {
    Ok(
        sqlx::query("DELETE FROM mlflow_ui_sessions WHERE workspace_id = $1 AND person = $2")
            .bind(workspace)
            .bind(person)
            .execute(&mut *c)
            .await?
            .rows_affected(),
    )
}

pub async fn delete_ui_sessions_of_person(c: &mut sqlx::AnyConnection, person: &str) -> Result<()> {
    sqlx::query("DELETE FROM mlflow_ui_tickets WHERE person = $1")
        .bind(person)
        .execute(&mut *c)
        .await?;
    sqlx::query("DELETE FROM mlflow_ui_sessions WHERE person = $1")
        .bind(person)
        .execute(&mut *c)
        .await?;
    Ok(())
}

/// Keeps a person's newest `keep` sessions of the framed screens in a workspace and ends the rest (and any that have run out). Rows living no
/// longer than `short_ms` are the framed tools' own query tokens, not sessions: they neither count nor are ended here.
pub async fn trim_ui_sessions(
    c: &mut sqlx::AnyConnection,
    workspace: &str,
    person: &str,
    keep: i64,
    now: i64,
    short_ms: i64,
) -> Result<()> {
    sqlx::query("DELETE FROM mlflow_ui_sessions WHERE workspace_id = $1 AND person = $2 AND expires_ms < $3")
        .bind(workspace)
        .bind(person)
        .bind(now)
        .execute(&mut *c)
        .await?;
    sqlx::query(
        "DELETE FROM mlflow_ui_sessions WHERE workspace_id = $1 AND person = $2 AND expires_ms - created_ms > $4 AND id_hash NOT IN \
         (SELECT id_hash FROM mlflow_ui_sessions WHERE workspace_id = $1 AND person = $2 AND expires_ms - created_ms > $4 ORDER BY created_ms DESC LIMIT $3)",
    )
    .bind(workspace)
    .bind(person)
    .bind(keep)
    .bind(short_ms)
    .execute(&mut *c)
    .await?;
    Ok(())
}

/// A one-time ticket for `MLflow`'s screens: the same columns as a session, in a table of their own.
pub async fn insert_ui_ticket(c: &mut sqlx::AnyConnection, s: &EditorSession) -> Result<()> {
    sqlx::query("DELETE FROM mlflow_ui_tickets WHERE expires_ms < $1")
        .bind(s.created_ms)
        .execute(&mut *c)
        .await?;
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "INSERT INTO mlflow_ui_tickets ({SESSION_COLUMNS}) VALUES ($1,$2,$3,$4,$5,$6,$7,$8)"
    )))
    .bind(&s.id_hash)
    .bind(&s.org_id)
    .bind(&s.workspace_id)
    .bind(&s.person)
    .bind(&s.identity)
    .bind(s.created_ms)
    .bind(s.expires_ms)
    .bind(s.last_seen_ms)
    .execute(&mut *c)
    .await?;
    Ok(())
}

/// Takes a ticket: it is gone whether or not it was still good, so it can only ever be tried once.
pub async fn take_ui_ticket(
    c: &mut sqlx::AnyConnection,
    id_hash: &str,
) -> Result<Option<EditorSession>> {
    let r = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT {SESSION_COLUMNS} FROM mlflow_ui_tickets WHERE id_hash = $1"
    )))
    .bind(id_hash)
    .fetch_optional(&mut *c)
    .await?;
    let ticket = r.as_ref().map(editor_session).transpose()?;
    if ticket.is_some() {
        let gone = sqlx::query("DELETE FROM mlflow_ui_tickets WHERE id_hash = $1")
            .bind(id_hash)
            .execute(&mut *c)
            .await?
            .rows_affected();
        // Two redeemers at once: only one of them deleted it.
        if gone == 0 {
            return Ok(None);
        }
    }
    Ok(ticket)
}
