//! Business logic for external connections and connection testing.

use std::time::Duration;

use serde_json::{Value, json};

use super::{
    model::{
        Connection, ConnectionKind, ConnectionRow, ConnectionTestResult, EgressGrant,
        IngestRequest, SaveConnectionRequest, valid_host, valid_name, valid_port,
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
        workspaces::service::{deny, open},
    },
    kernel::{
        auth::Identity,
        error::{Error, Result},
        now_ms,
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

async fn admin(
    app: &App,
    identity: &Identity,
    workspace: &str,
    action: &'static str,
) -> Result<String> {
    let (w, standing) = open(app, identity, workspace).await?;
    if !standing.is_admin() || identity.confined_to.is_some() || identity.scope.is_some() {
        return Err(deny(app, identity, &w, action).await);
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

/// Lists connections in a workspace.
/// Admins see full connection records (without passwords); members see only `name` and `kind`.
pub async fn list(app: &App, identity: &Identity, workspace: &str) -> Result<Vec<Value>> {
    let (_, standing) = open(app, identity, workspace).await?;
    let rows = store::list_connections(app.db.pool(), workspace).await?;
    let is_admin =
        standing.is_admin() && identity.confined_to.is_none() && identity.scope.is_none();
    Ok(rows
        .into_iter()
        .map(|r| {
            if is_admin {
                json!(r.to_view())
            } else {
                json!(r.to_summary())
            }
        })
        .collect())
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

/// Creates a connection (admin only). Password is stored in OpenBao at `connections/<ws>/<name>#password`.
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
        .ok_or_else(|| Error::Invalid("connection kind must be postgres or mysql".into()))?;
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
    let allowed = validate_allowed_hosts(&req.allowed_hosts)?;

    if store::get_connection(app.db.pool(), workspace, name)
        .await?
        .is_some()
    {
        return Err(Error::Conflict(format!(
            "connection `{name}` already exists"
        )));
    }

    let vault = app
        .vault
        .as_deref()
        .ok_or_else(|| Error::Unavailable("vault unavailable".into()))?;
    let path = secret_path(workspace, name);
    let version = vault
        .write_version(&path, &json!({ "password": password }))
        .await
        .map_err(|_| Error::Unavailable("vault unavailable".into()))?;

    let now = now_ms();
    let row = ConnectionRow {
        workspace_id: workspace.to_owned(),
        org_id: org.clone(),
        name: name.to_owned(),
        kind: kind.as_str().to_owned(),
        host: host.to_owned(),
        port: req.port,
        database: req.database.unwrap_or_default().trim().to_owned(),
        username: req.username.unwrap_or_default().trim().to_owned(),
        secret_path: path,
        secret_version: version,
        allowed_hosts: serde_json::to_string(&allowed).unwrap_or_else(|_| "[]".into()),
        last_tested_ms: None,
        status: "untested".into(),
        created_by: format!("user:{}", identity.subject),
        created_ms: now,
        updated_ms: now,
    };

    let mut uow = Uow::begin(app).await?;
    store::insert_connection(&mut *uow.tx, &row).await?;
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

/// Updates a connection (admin only). Rotates password in OpenBao if a non-empty `password` is supplied.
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
        .ok_or_else(|| Error::Invalid("connection kind must be postgres or mysql".into()))?;
    let host = req.host.trim();
    if !valid_host(host) {
        return Err(Error::Invalid("host is required and must be valid".into()));
    }
    if !valid_port(req.port) {
        return Err(Error::Invalid("port must be between 1 and 65535".into()));
    }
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
    row.database = req.database.unwrap_or(row.database).trim().to_owned();
    row.username = req.username.unwrap_or(row.username).trim().to_owned();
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

/// Deletes a connection (admin only) and destroys its OpenBao secret path.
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

/// Tests a connection by running a real `SELECT 1` job through the runner's egress door.
pub async fn test_connection(
    app: &App,
    ctx: &Ctx<'_>,
    name: &str,
    target_compute: Option<String>,
    wait_s: Option<u64>,
) -> Result<ConnectionTestResult> {
    let _org = admin(app, ctx.identity, &ctx.workspace.id, "test a connection").await?;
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

    let parsed: Option<ConnectionTestResult> = run
        .stdout
        .lines()
        .rev()
        .find_map(|line| serde_json::from_str::<ConnectionTestResult>(line.trim()).ok());

    let result = match parsed {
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
    };

    let status = if result.ok { "ok" } else { "failed" };
    let _ = store::update_test_status(
        app.db.pool(),
        &ctx.workspace.id,
        &row.name,
        status,
        tested_ms,
    )
    .await;

    Ok(result)
}

/// Checks that every named connection exists in `workspace`.
pub async fn ensure_exist(app: &App, workspace: &str, names: &[String]) -> Result<()> {
    if names.len() > 8 {
        return Err(Error::Invalid("a job uses at most 8 connections".into()));
    }
    for name in names {
        if store::get_connection(app.db.pool(), workspace, name)
            .await?
            .is_none()
        {
            return Err(Error::NotFound(format!("no such connection `{name}`")));
        }
    }
    Ok(())
}

/// Resolves egress grants for the runner when leasing a run.
pub async fn egress_grants(
    app: &App,
    workspace: &str,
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
            allowed_hosts,
        });
    }
    Ok(grants)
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
        target: req.target_compute,
        memory_mb: Some(1024),
        cpu_millis: None,
        timeout_s: Some(900),
    };
    compute::submit_job(app, ctx, job).await
}
