//! Business logic for governed external connections and ingestion.

use std::time::Duration;

use serde_json::json;

use super::{
    model::{
        Connection, ConnectionKind, ConnectionRow, ConnectionTestResult, EgressGrant,
        IngestRequest, SaveConnectionRequest, ServerLink, is_private_host_literal, valid_ca_pem,
        valid_host, valid_name, valid_port,
    },
    store,
};
use crate::{
    compute::{
        model::{Run, is_terminal},
        service::{self as compute, Ctx, JobRequest},
    },
    governance::{
        audit::{model::Who, service::Uow},
        catalogs::service as catalogs,
        iam::service as iam,
        workspaces::service::{deny, open},
    },
    kernel::{
        auth::Identity,
        authz::{Level, Link, Privilege, Side, Target, metastore_id},
        error::{Error, Result},
        new_id, now_ms,
        state::App,
    },
};

const TEST_JOB: &str = include_str!("test_job.py");
const INGEST_JOB: &str = include_str!("ingest_job.py");

fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

fn secret_path(workspace: &str, name: &str) -> String {
    format!("connections/{workspace}/{name}")
}

#[must_use]
pub fn target_of(row: &ConnectionRow) -> Target {
    Target {
        chain: vec![
            Link {
                id: row.id.clone(),
                level: Level::Leaf,
                owner: row.created_by.clone(),
            },
            Link {
                id: metastore_id(&row.org_id),
                level: Level::Metastore,
                owner: String::new(),
            },
        ],
        label: format!("connection {}", row.name),
    }
}

async fn admin(
    app: &App,
    identity: &Identity,
    workspace: &str,
    action: &'static str,
) -> Result<String> {
    let (w, standing) = open(app, identity, workspace).await?;
    if !standing.is_admin() || identity.confined_to.is_some() || identity.scope.is_some() {
        let _ = deny(app, identity, &w, action).await;
        return Err(Error::NotFound("no such connection".into()));
    }
    Ok(w.org_id)
}

fn validate_allowed_hosts(hosts: &[String]) -> Result<Vec<String>> {
    let mut clean = Vec::with_capacity(hosts.len());
    for h in hosts {
        let trimmed = h.trim();
        if trimmed.is_empty() {
            continue;
        }
        if !valid_host(trimmed) {
            return Err(Error::Invalid(format!(
                "allowed_hosts entry `{trimmed}` is not valid"
            )));
        }
        clean.push(trimmed.to_owned());
    }
    Ok(clean)
}

fn validate_tls(
    host: &str,
    tls_mode: Option<&str>,
    ca_pem: Option<&str>,
) -> Result<(String, String)> {
    let mode = tls_mode.unwrap_or("require").trim().to_ascii_lowercase();
    if !matches!(mode.as_str(), "require" | "disable") {
        return Err(Error::Invalid("tls_mode must be require or disable".into()));
    }
    if mode == "disable" && !is_private_host_literal(host) {
        return Err(Error::Invalid(
            "tls_mode 'disable' is only allowed on a private or loopback address".into(),
        ));
    }
    let pem = ca_pem.unwrap_or("").trim().to_owned();
    if !valid_ca_pem(&pem) {
        return Err(Error::Invalid(
            "ca_pem must be a valid PEM certificate".into(),
        ));
    }
    Ok((mode, pem))
}

/// Lists connections visible to the caller in a workspace.
/// Admins see full records (without passwords); other members see `{name, kind}` only for connections
/// they hold `USE_CONNECTION` on.
pub async fn list(
    app: &App,
    identity: &Identity,
    sides: &[Side],
    workspace: &str,
) -> Result<Vec<super::model::ListedConnection>> {
    let (w, standing) = open(app, identity, workspace).await?;
    let rows = store::list_connections(app.db.pool(), workspace).await?;
    let is_admin =
        standing.is_admin() && identity.confined_to.is_none() && identity.scope.is_none();
    if is_admin {
        return Ok(rows
            .into_iter()
            .map(|r| super::model::ListedConnection::Settings(r.to_view()))
            .collect());
    }
    let mut out = Vec::new();
    for r in rows {
        let target = target_of(&r);
        if iam::may(
            app,
            identity,
            &w.org_id,
            sides,
            Privilege::UseConnection,
            &target,
        )
        .await?
        {
            out.push(super::model::ListedConnection::Summary(r.to_summary()));
        }
    }
    Ok(out)
}

/// Gets a single connection (admin only; 404 otherwise).
pub async fn get(
    app: &App,
    identity: &Identity,
    workspace: &str,
    name: &str,
) -> Result<Connection> {
    let _org = admin(app, identity, workspace, "read a connection").await?;
    let row = store::get_connection(app.db.pool(), workspace, name)
        .await?
        .ok_or_else(|| Error::NotFound("no such connection".into()))?;
    Ok(row.to_view())
}

/// Creates a connection (admin only). Inserts the DB row first to claim the name before writing `OpenBao`.
pub async fn create(
    app: &App,
    identity: &Identity,
    workspace: &str,
    req: SaveConnectionRequest,
) -> Result<Connection> {
    let org = admin(app, identity, workspace, "create a connection").await?;
    let name = req.name.trim();
    if !valid_name(name) {
        return Err(Error::Invalid(
            "connection name must be lower-case letters, digits, `_` or `-`, starting with a letter, up to 64 chars".into(),
        ));
    }
    let kind = ConnectionKind::parse(req.kind.trim())
        .ok_or_else(|| Error::Invalid("connection kind must be postgres".into()))?;
    let host = req.host.trim();
    if !valid_host(host) {
        return Err(Error::Invalid("host is required and must be valid".into()));
    }
    if !valid_port(req.port) {
        return Err(Error::Invalid("port must be between 1 and 65535".into()));
    }
    let password = req.password.as_deref().unwrap_or("");
    if password.is_empty() || password.len() > 8192 {
        return Err(Error::Invalid(
            "password is required (1 to 8192 chars)".into(),
        ));
    }
    let (tls_mode, ca_pem) = validate_tls(host, req.tls_mode.as_deref(), req.ca_pem.as_deref())?;
    let allowed = validate_allowed_hosts(&req.allowed_hosts)?;

    let vault = app
        .vault
        .as_deref()
        .ok_or_else(|| Error::Unavailable("vault unavailable".into()))?;
    let path = secret_path(workspace, name);
    let now = now_ms();
    let mut row = ConnectionRow {
        id: new_id(),
        workspace_id: workspace.to_owned(),
        org_id: org.clone(),
        name: name.to_owned(),
        kind: kind.as_str().to_owned(),
        host: host.to_owned(),
        port: req.port,
        database: req.database.unwrap_or_default().trim().to_owned(),
        username: req.username.unwrap_or_default().trim().to_owned(),
        tls_mode,
        ca_pem,
        secret_path: path.clone(),
        secret_version: 0,
        allowed_hosts: serde_json::to_string(&allowed).unwrap_or_else(|_| "[]".into()),
        last_tested_ms: None,
        status: "untested".into(),
        created_by: format!("user:{}", identity.subject),
        created_ms: now,
        updated_ms: now,
    };

    // Claim the (workspace_id, name) row first so two concurrent admins cannot overwrite each other's vault secret.
    if let Err(err) = store::insert_connection(app.db.pool(), &row).await {
        if store::get_connection(app.db.pool(), workspace, name)
            .await?
            .is_some()
        {
            return Err(Error::Conflict(format!(
                "connection `{name}` already exists"
            )));
        }
        return Err(err);
    }

    let Ok(version) = vault
        .write_version(&path, &json!({ "password": password }))
        .await
    else {
        let _ = store::delete_connection(app.db.pool(), workspace, name).await;
        return Err(Error::Unavailable("vault unavailable".into()));
    };
    row.secret_version = version;

    let mut uow = Uow::begin(app).await?;
    store::set_secret_version(&mut *uow.tx, workspace, name, version).await?;
    uow.audit(
        &org,
        &Who::of(identity),
        "workspace.connection.create",
        name,
        "ok",
    )
    .await?;
    uow.commit().await?;

    Ok(row.to_view())
}

/// Updates a connection (admin only; 404 otherwise). Rotates password in `OpenBao` if non-empty `password` is supplied.
pub async fn update(
    app: &App,
    identity: &Identity,
    workspace: &str,
    name: &str,
    req: SaveConnectionRequest,
) -> Result<Connection> {
    let org = admin(app, identity, workspace, "update a connection").await?;
    let mut row = store::get_connection(app.db.pool(), workspace, name)
        .await?
        .ok_or_else(|| Error::NotFound("no such connection".into()))?;

    let kind = ConnectionKind::parse(req.kind.trim())
        .ok_or_else(|| Error::Invalid("connection kind must be postgres".into()))?;
    let host = req.host.trim();
    if !valid_host(host) {
        return Err(Error::Invalid("host is required and must be valid".into()));
    }
    if !valid_port(req.port) {
        return Err(Error::Invalid("port must be between 1 and 65535".into()));
    }
    let (tls_mode, ca_pem) = validate_tls(
        host,
        req.tls_mode.as_deref().or(Some(row.tls_mode.as_str())),
        req.ca_pem.as_deref().or(Some(row.ca_pem.as_str())),
    )?;
    let allowed = validate_allowed_hosts(&req.allowed_hosts)?;

    let mut rotated_from: Option<i64> = None;
    if let Some(password) = req.password.as_deref()
        && !password.is_empty()
    {
        if password.len() > 8192 {
            return Err(Error::Invalid("password must be at most 8192 chars".into()));
        }
        let vault = app
            .vault
            .as_deref()
            .ok_or_else(|| Error::Unavailable("vault unavailable".into()))?;
        let new_ver = vault
            .write_version(&row.secret_path, &json!({ "password": password }))
            .await
            .map_err(|_| Error::Unavailable("vault unavailable".into()))?;
        rotated_from = Some(row.secret_version);
        row.secret_version = new_ver;
    }

    row.kind = kind.as_str().to_owned();
    row.host = host.to_owned();
    row.port = req.port;
    if let Some(d) = req.database {
        d.trim().clone_into(&mut row.database);
    }
    if let Some(u) = req.username {
        u.trim().clone_into(&mut row.username);
    }
    row.tls_mode = tls_mode;
    row.ca_pem = ca_pem;
    row.allowed_hosts = serde_json::to_string(&allowed).unwrap_or_else(|_| "[]".into());
    row.updated_ms = now_ms();

    let mut uow = Uow::begin(app).await?;
    store::update_connection(&mut *uow.tx, &row).await?;
    uow.audit(
        &org,
        &Who::of(identity),
        "workspace.connection.update",
        name,
        "ok",
    )
    .await?;
    uow.commit().await?;

    if let Some(old_ver) = rotated_from
        && row.secret_version > old_ver
        && let Some(vault) = app.vault.as_deref()
    {
        let obsolete: Vec<i64> = (1..row.secret_version).collect();
        let _ = vault.destroy_versions(&row.secret_path, &obsolete).await;
    }

    Ok(row.to_view())
}

/// Deletes a connection (admin only; 404 otherwise), forgets its grants, and destroys its `OpenBao` secret path.
pub async fn delete(app: &App, identity: &Identity, workspace: &str, name: &str) -> Result<()> {
    let org = admin(app, identity, workspace, "delete a connection").await?;
    let row = store::get_connection(app.db.pool(), workspace, name)
        .await?
        .ok_or_else(|| Error::NotFound("no such connection".into()))?;

    let mut uow = Uow::begin(app).await?;
    let gone = store::delete_connection(&mut *uow.tx, workspace, name).await?;
    if !gone {
        return Err(Error::NotFound("no such connection".into()));
    }
    iam::forget_securable(&mut uow, &org, &row.id).await?;
    uow.audit(
        &org,
        &Who::of(identity),
        "workspace.connection.delete",
        name,
        "ok",
    )
    .await?;
    uow.commit().await?;

    if let Some(vault) = app.vault.as_deref() {
        let _ = vault.destroy_path(&row.secret_path).await;
    }
    Ok(())
}

/// Lists grants on a connection (admin only; 404 otherwise).
pub async fn list_grants(
    app: &App,
    identity: &Identity,
    sides: &[Side],
    workspace: &str,
    name: &str,
) -> Result<super::model::ConnectionGrants> {
    let org = admin(app, identity, workspace, "list connection grants").await?;
    let row = store::get_connection(app.db.pool(), workspace, name)
        .await?
        .ok_or_else(|| Error::NotFound("no such connection".into()))?;
    let target = target_of(&row);
    let grants = iam::list(app, identity, &org, sides, &target)
        .await
        .map_err(|_| Error::NotFound("no such connection".into()))?;
    let items = grants
        .into_iter()
        .map(|(principal, privileges)| super::model::ConnectionGrant {
            principal,
            privileges,
        })
        .collect();
    Ok(super::model::ConnectionGrants { items })
}

/// Assigns or revokes `USE_CONNECTION` (or `MANAGE`) on a connection (admin only; 404 otherwise).
pub async fn change_grants(
    app: &App,
    identity: &Identity,
    sides: &[Side],
    workspace: &str,
    name: &str,
    principal: &str,
    grant: bool,
) -> Result<()> {
    let org = admin(app, identity, workspace, "change connection grants").await?;
    let row = store::get_connection(app.db.pool(), workspace, name)
        .await?
        .ok_or_else(|| Error::NotFound("no such connection".into()))?;
    let target = target_of(&row);
    if grant {
        if principal.trim().is_empty() || !principal.contains(':') {
            return Err(Error::Invalid(
                "principal must be like user:<id> or group:<id>".into(),
            ));
        }
        iam::require(app, identity, &org, sides, Privilege::Manage, &target)
            .await
            .map_err(|_| Error::NotFound("no such connection".into()))?;
        let mut uow = Uow::begin(app).await?;
        iam::grant_privileges(
            &mut uow,
            &org,
            principal,
            target.id(),
            &[Privilege::UseConnection],
            &format!("user:{}", identity.subject),
        )
        .await?;
        uow.audit(
            &org,
            &Who::of(identity),
            "grant",
            &format!("{} -> {principal} (USE_CONNECTION)", target.label),
            "ok",
        )
        .await?;
        uow.commit().await
    } else {
        iam::revoke(app, identity, &org, sides, &target, principal)
            .await
            .map_err(|e| match e {
                Error::Invalid(_) => e,
                _ => Error::NotFound("no such connection".into()),
            })
    }
}

fn parse_test_result(run: &Run) -> ConnectionTestResult {
    let parsed: Option<ConnectionTestResult> = run
        .stdout
        .lines()
        .rev()
        .find_map(|line| serde_json::from_str::<ConnectionTestResult>(line.trim()).ok());
    match parsed {
        Some(mut res) => {
            res.run_id = Some(run.id.clone());
            if !res.ok && res.message.is_none() && !run.error.is_empty() {
                res.message = Some(run.error.clone());
            }
            res
        }
        None => ConnectionTestResult {
            ok: run.state == "succeeded",
            version: None,
            message: Some(if !run.error.is_empty() {
                run.error.clone()
            } else if !run.stderr.is_empty() {
                run.stderr
                    .lines()
                    .last()
                    .unwrap_or("test failed")
                    .to_owned()
            } else {
                format!("test run ended with state {}", run.state)
            }),
            latency_ms: None,
            tables: Vec::new(),
            run_id: Some(run.id.clone()),
        },
    }
}

/// Tests a connection by running a real `SELECT 1` job through the runner's egress door, and audits the result.
pub async fn test_connection(
    app: &App,
    ctx: &Ctx<'_>,
    name: &str,
    target_compute: Option<String>,
    wait_s: Option<u64>,
) -> Result<ConnectionTestResult> {
    let org = admin(app, ctx.identity, &ctx.workspace.id, "test a connection").await?;
    let row = store::get_connection(app.db.pool(), &ctx.workspace.id, name)
        .await?
        .ok_or_else(|| Error::NotFound("no such connection".into()))?;

    let spec = json!({
        "connection": row.name,
        "kind": row.kind,
        "database": row.database,
        "username": row.username,
    });
    let script = TEST_JOB.replace("__SPEC__", &hex_encode(spec.to_string().as_bytes()));
    let job = JobRequest {
        title: format!("Test connection {}", row.name),
        script,
        file: None,
        inputs: Vec::new(),
        reads: Vec::new(),
        python_path: Vec::new(),
        secrets: Vec::new(),
        connections: vec![row.name.clone()],
        commit: None,
        output: String::new(),
        table_writes: Vec::new(),
        fetch: None,
        features: None,
        target: target_compute,
        memory_mb: None,
        cpu_millis: None,
        timeout_s: Some(60),
    };

    let run = compute::submit_job(app, ctx, job).await?;
    let run = compute::wait(
        app,
        ctx,
        run,
        Duration::from_secs(wait_s.unwrap_or(30).min(60)),
    )
    .await?;

    let tested_ms = now_ms();
    if !is_terminal(&run.state) {
        return Ok(ConnectionTestResult {
            ok: false,
            version: None,
            message: Some("connection test did not finish in time; check the run".into()),
            latency_ms: None,
            tables: Vec::new(),
            run_id: Some(run.id),
        });
    }

    let result = parse_test_result(&run);

    let status = if result.ok { "ok" } else { "failed" };
    let mut uow = Uow::begin(app).await?;
    store::update_test_status(
        &mut *uow.tx,
        &ctx.workspace.id,
        &row.name,
        status,
        tested_ms,
    )
    .await?;
    uow.audit(
        &org,
        &Who::of(ctx.identity),
        "workspace.connection.test",
        &row.name,
        status,
    )
    .await?;
    uow.commit().await?;

    Ok(result)
}

/// Checks that every named connection exists in `workspace` and that `identity` (+ `sides`) holds
/// `USE_CONNECTION` via `iam::service`. Returns `404` on any missing or unauthorized connection.
pub async fn require_connections(
    app: &App,
    identity: &Identity,
    workspace: &str,
    org: &str,
    sides: &[Side],
    names: &[String],
) -> Result<Vec<(String, String)>> {
    if names.len() > 8 {
        return Err(Error::Invalid("a job uses at most 8 connections".into()));
    }
    let mut out = Vec::with_capacity(names.len());
    for name in names {
        let row = store::get_connection(app.db.pool(), workspace, name)
            .await?
            .ok_or_else(|| Error::NotFound(format!("no such connection `{name}`")))?;
        let target = target_of(&row);
        if iam::require(app, identity, org, sides, Privilege::UseConnection, &target)
            .await
            .is_err()
        {
            return Err(Error::NotFound(format!("no such connection `{name}`")));
        }
        out.push((row.id, row.name));
    }
    Ok(out)
}

/// Resolves egress grants for the runner when leasing a run (re-checking `USE_CONNECTION` as `identity`+`sides`).
pub async fn egress_grants(
    app: &App,
    identity: &Identity,
    workspace: &str,
    org: &str,
    sides: &[Side],
    names: &[String],
) -> Result<Vec<EgressGrant>> {
    if names.is_empty() {
        return Ok(Vec::new());
    }
    let vault = app
        .vault
        .as_deref()
        .ok_or_else(|| Error::Unavailable("vault unavailable".into()))?;
    let mut grants = Vec::with_capacity(names.len());
    for name in names {
        let row = store::get_connection(app.db.pool(), workspace, name)
            .await?
            .ok_or_else(|| Error::NotFound(format!("no such connection `{name}`")))?;
        let target = target_of(&row);
        if iam::require(app, identity, org, sides, Privilege::UseConnection, &target)
            .await
            .is_err()
        {
            return Err(Error::NotFound(format!("no such connection `{name}`")));
        }
        let kind = ConnectionKind::parse(&row.kind)
            .ok_or_else(|| Error::Invalid(format!("unsupported connection kind {}", row.kind)))?;
        let port = row
            .port
            .and_then(|p| u16::try_from(p).ok())
            .filter(|&p| p > 0)
            .unwrap_or_else(|| kind.default_port());
        let data = vault
            .read_version(&row.secret_path, row.secret_version)
            .await
            .map_err(|_| Error::Unavailable("connection secret unavailable".into()))?;
        let password = data
            .get("password")
            .and_then(|v| v.as_str())
            .ok_or_else(|| Error::Unavailable("connection password missing in vault".into()))?
            .to_owned();
        let allowed_hosts: Vec<String> =
            serde_json::from_str(&row.allowed_hosts).unwrap_or_default();
        grants.push(EgressGrant {
            name: row.name,
            host: row.host,
            port,
            kind: row.kind,
            database: row.database,
            username: row.username,
            password,
            tls_mode: row.tls_mode,
            ca_pem: row.ca_pem,
            allowed_hosts,
        });
    }
    Ok(grants)
}

/// What the server needs to open its own connection to a workspace connection's database: the row and its password, read from the vault by
/// reference at the pinned version. The caller has checked who may use it. Missing, and a vault that does not answer, are told apart.
///
/// # Errors
/// No such connection, or the vault does not have its secret.
pub async fn server_link(app: &App, workspace: &str, name: &str) -> Result<ServerLink> {
    let row = store::get_connection(app.db.pool(), workspace, name)
        .await?
        .ok_or_else(|| Error::NotFound(format!("no such connection `{name}`")))?;
    let kind = ConnectionKind::parse(&row.kind)
        .ok_or_else(|| Error::Invalid(format!("unsupported connection kind {}", row.kind)))?;
    let vault = app
        .vault
        .as_deref()
        .ok_or_else(|| Error::Unavailable("vault unavailable".into()))?;
    let data = vault
        .read_version(&row.secret_path, row.secret_version)
        .await
        .map_err(|_| Error::Unavailable("connection secret unavailable".into()))?;
    let password = data
        .get("password")
        .and_then(|v| v.as_str())
        .ok_or_else(|| Error::Unavailable("connection password missing in vault".into()))?
        .to_owned();
    Ok(ServerLink {
        id: row.id,
        version: row.secret_version,
        updated_ms: row.updated_ms,
        kind: row.kind,
        host: row.host,
        port: row
            .port
            .and_then(|p| u16::try_from(p).ok())
            .filter(|&p| p > 0)
            .unwrap_or_else(|| kind.default_port()),
        database: row.database,
        username: row.username,
        password,
        tls_mode: row.tls_mode,
        ca_pem: row.ca_pem,
        allowed_hosts: serde_json::from_str(&row.allowed_hosts).unwrap_or_default(),
    })
}

async fn validate_ingest_request(
    app: &App,
    ctx: &Ctx<'_>,
    req: &IngestRequest,
) -> Result<(String, bool)> {
    let has_tables = !req.source.tables.is_empty();
    let has_query = req
        .source
        .query
        .as_deref()
        .is_some_and(|q| !q.trim().is_empty());
    if !has_tables && !has_query {
        return Err(Error::Invalid(
            "ingest source must specify tables or a SQL query".into(),
        ));
    }
    if has_tables && has_query {
        return Err(Error::Invalid(
            "ingest source takes tables or a SQL query, not both".into(),
        ));
    }

    let mode = if req.mode.trim().is_empty() {
        "replace"
    } else {
        req.mode.trim()
    };
    if !matches!(mode, "create" | "replace" | "append" | "merge") {
        return Err(Error::Invalid(
            "mode must be create, replace, append or merge".into(),
        ));
    }
    if mode == "merge" && req.key.as_deref().is_none_or(|k| k.trim().is_empty()) {
        return Err(Error::Invalid("merge mode requires a key column".into()));
    }

    let parts: Vec<String> = req.target.split('.').map(str::to_owned).collect();
    if parts.len() != 3
        || parts
            .iter()
            .any(|p| !crate::governance::catalogs::model::valid_name(p))
    {
        return Err(Error::Invalid(
            "name the table as catalog.schema.table, in lower case with digits and underscores"
                .into(),
        ));
    }
    let exists = catalogs::resolve(app, &ctx.workspace.id, &ctx.workspace.org_id, &parts)
        .await
        .is_ok();
    if mode == "create" && exists {
        return Err(Error::Conflict(format!(
            "{} already exists: use mode replace, append or merge",
            req.target
        )));
    }
    if matches!(mode, "append" | "merge") && !exists {
        return Err(Error::NotFound(format!(
            "target table {} does not exist",
            req.target
        )));
    }
    Ok((mode.to_owned(), exists))
}

/// Submits an ingestion job that reads from a declared connection through the runner's egress door
/// using `dlt` and writes an Iceberg table through the catalog door.
pub async fn submit_ingest(app: &App, ctx: &Ctx<'_>, req: IngestRequest) -> Result<Run> {
    let conn_name = req.connection.trim();
    if conn_name.is_empty() {
        return Err(Error::Invalid("connection name is required".into()));
    }
    let row = store::get_connection(app.db.pool(), &ctx.workspace.id, conn_name)
        .await?
        .ok_or_else(|| Error::NotFound(format!("no such connection `{conn_name}`")))?;
    let target = target_of(&row);
    if iam::require(
        app,
        ctx.identity,
        &ctx.workspace.org_id,
        ctx.sides,
        Privilege::UseConnection,
        &target,
    )
    .await
    .is_err()
    {
        return Err(Error::NotFound(format!("no such connection `{conn_name}`")));
    }

    let (mode, exists) = validate_ingest_request(app, ctx, &req).await?;

    let spec = json!({
        "workspace": ctx.workspace.id,
        "connection": row.name,
        "kind": row.kind,
        "database": row.database,
        "username": row.username,
        "source": req.source,
        "target": req.target,
        "mode": mode,
        "key": req.key,
        "exists": exists,
    });
    let script = INGEST_JOB.replace("__SPEC__", &hex_encode(spec.to_string().as_bytes()));
    let job = JobRequest {
        title: format!("Ingest {} into {}", row.name, req.target),
        script,
        file: None,
        inputs: Vec::new(),
        reads: Vec::new(),
        python_path: Vec::new(),
        secrets: Vec::new(),
        connections: vec![row.name],
        commit: None,
        output: String::new(),
        table_writes: vec![req.target],
        fetch: None,
        features: None,
        target: req.target_compute,
        memory_mb: Some(1024),
        cpu_millis: None,
        timeout_s: Some(900),
    };
    compute::submit_job(app, ctx, job).await
}
