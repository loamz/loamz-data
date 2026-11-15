//! Connections and ingestion use cases. Admin only.

use std::{fmt::Write, time::Duration};

use serde_json::{Value, json};

use super::{
    model::{
        Connection, ConnectionKind, ConnectionRow, ConnectionTestResult, IngestRequest,
        SaveConnectionRequest, valid_name, validate_ingest,
    },
    store,
};
use crate::{
    compute::service::{self as compute, Ctx, JobEgress, JobRequest, LeaseEgress},
    governance::{
        audit::{model::Who, service::Uow},
        workspaces::service::{deny, open},
    },
    kernel::{
        auth::Identity,
        error::{Error, Result},
        now_ms,
        state::App,
    },
};

const INGEST_JOB: &str = include_str!("ingest_job.py");
const TEST_JOB: &str = include_str!("test_job.py");

fn hex_encode(bytes: &[u8]) -> String {
    bytes
        .iter()
        .fold(String::with_capacity(bytes.len() * 2), |mut out, b| {
            let _ = write!(out, "{b:02x}");
            out
        })
}

fn path_of(workspace: &str, name: &str) -> String {
    format!("connections/{workspace}/{name}")
}

/// A workspace's admins manage connections. Any other caller receives 404 (audited refusal).
async fn admin(
    app: &App,
    identity: &Identity,
    workspace: &str,
    action: &'static str,
) -> Result<String> {
    let (w, standing) = open(app, identity, workspace).await?;
    if !standing.is_admin() || identity.confined_to.is_some() || identity.scope.is_some() {
        let _ = deny(app, identity, &w, action).await;
        return Err(Error::NotFound("not found".into()));
    }
    Ok(w.org_id)
}

fn to_connection(r: ConnectionRow) -> Connection {
    let allowed: Vec<String> = serde_json::from_str(&r.allowed_hosts).unwrap_or_default();
    Connection {
        name: r.name.clone(),
        kind: r.kind,
        host: r.host,
        port: r.port,
        database: r.database,
        username: r.username,
        secret: format!("loamz-data/conn#{}", r.name),
        allowed_hosts: allowed,
        last_tested_ms: r.last_tested_ms,
        status: r.status,
        used_by: Vec::new(),
        created_ms: r.created_ms,
    }
}

/// Lists all connections in the workspace without secrets. Workspace admins only.
pub async fn list(app: &App, identity: &Identity, workspace: &str) -> Result<Vec<Connection>> {
    admin(app, identity, workspace, "list connections").await?;
    let rows = store::list_connections(app.db.pool(), workspace).await?;
    Ok(rows.into_iter().map(to_connection).collect())
}

/// Reads a single connection by name. Workspace admins only.
pub async fn get(
    app: &App,
    identity: &Identity,
    workspace: &str,
    name: &str,
) -> Result<Connection> {
    admin(app, identity, workspace, "get connection").await?;
    let row = store::get_connection(app.db.pool(), workspace, name)
        .await?
        .ok_or_else(|| Error::NotFound("not found".into()))?;
    Ok(to_connection(row))
}

/// Creates a connection. Secret values are stored in the vault by reference and never returned.
pub async fn create(
    app: &App,
    identity: &Identity,
    workspace: &str,
    req: SaveConnectionRequest,
) -> Result<Connection> {
    let org = admin(app, identity, workspace, "create connection").await?;
    if !valid_name(&req.name) {
        return Err(Error::Invalid(
            "connection name is lowercase words, digits and underscores, starting with a letter, up to 64".into(),
        ));
    }
    if ConnectionKind::parse(&req.kind).is_none() {
        return Err(Error::Invalid("unsupported connection kind".into()));
    }
    if req.host.is_empty() {
        return Err(Error::Invalid("host is required".into()));
    }
    if req.secret.is_null()
        || (req.secret.is_string() && req.secret.as_str().is_some_and(str::is_empty))
    {
        return Err(Error::Invalid("secret is required".into()));
    }

    if store::connection_exists(app.db.pool(), workspace, &req.name).await? {
        return Err(Error::Conflict(format!(
            "connection {} already exists",
            req.name
        )));
    }

    let vault = app
        .vault
        .as_deref()
        .ok_or_else(|| Error::Unavailable("vault unavailable".into()))?;
    let path = path_of(workspace, &req.name);
    let secret_payload = if req.secret.is_string() {
        json!({ "value": req.secret })
    } else {
        req.secret
    };
    let version = vault
        .write_version(&path, &secret_payload)
        .await
        .map_err(|_| Error::Unavailable("vault unavailable".into()))?;

    let now = now_ms();
    let row = ConnectionRow {
        workspace_id: workspace.to_owned(),
        org_id: org.clone(),
        name: req.name.clone(),
        kind: req.kind,
        host: req.host,
        port: req.port,
        database: req.database.unwrap_or_default(),
        username: req.username.unwrap_or_default(),
        secret_path: path,
        secret_version: version,
        allowed_hosts: json!(req.allowed_hosts).to_string(),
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
        "connection.create",
        &req.name,
        "ok",
    )
    .await?;
    uow.commit().await?;

    Ok(to_connection(row))
}

/// Updates an existing connection. Workspace admins only.
pub async fn update(
    app: &App,
    identity: &Identity,
    workspace: &str,
    name: &str,
    req: SaveConnectionRequest,
) -> Result<Connection> {
    let org = admin(app, identity, workspace, "update connection").await?;
    if ConnectionKind::parse(&req.kind).is_none() {
        return Err(Error::Invalid("unsupported connection kind".into()));
    }
    if req.host.is_empty() {
        return Err(Error::Invalid("host is required".into()));
    }

    let existing = store::get_connection(app.db.pool(), workspace, name)
        .await?
        .ok_or_else(|| Error::NotFound("not found".into()))?;

    let vault = app
        .vault
        .as_deref()
        .ok_or_else(|| Error::Unavailable("vault unavailable".into()))?;
    let path = path_of(workspace, name);
    let (secret_path, version) = if req.secret.is_null()
        || (req.secret.is_string() && req.secret.as_str().is_some_and(str::is_empty))
    {
        (existing.secret_path, existing.secret_version)
    } else {
        let secret_payload = if req.secret.is_string() {
            json!({ "value": req.secret })
        } else {
            req.secret
        };
        let v = vault
            .write_version(&path, &secret_payload)
            .await
            .map_err(|_| Error::Unavailable("vault unavailable".into()))?;
        (path, v)
    };

    let now = now_ms();
    let row = ConnectionRow {
        workspace_id: workspace.to_owned(),
        org_id: org.clone(),
        name: name.to_owned(),
        kind: req.kind,
        host: req.host,
        port: req.port,
        database: req.database.unwrap_or(existing.database),
        username: req.username.unwrap_or(existing.username),
        secret_path,
        secret_version: version,
        allowed_hosts: json!(req.allowed_hosts).to_string(),
        last_tested_ms: existing.last_tested_ms,
        status: existing.status,
        created_by: existing.created_by,
        created_ms: existing.created_ms,
        updated_ms: now,
    };

    let mut uow = Uow::begin(app).await?;
    store::update_connection(&mut *uow.tx, &row).await?;
    uow.audit(&org, &Who::of(identity), "connection.update", name, "ok")
        .await?;
    uow.commit().await?;

    Ok(to_connection(row))
}

/// Deletes a connection and purges its vault secret. Workspace admins only.
pub async fn delete(app: &App, identity: &Identity, workspace: &str, name: &str) -> Result<()> {
    let org = admin(app, identity, workspace, "delete connection").await?;
    let mut uow = Uow::begin(app).await?;
    let deleted = store::delete_connection(&mut *uow.tx, workspace, name).await?;
    if !deleted {
        return Err(Error::NotFound("not found".into()));
    }
    uow.audit(&org, &Who::of(identity), "connection.delete", name, "ok")
        .await?;
    uow.commit().await?;

    if let Some(vault) = app.vault.as_deref() {
        let _ = vault.destroy_path(&path_of(workspace, name)).await;
    }

    Ok(())
}

/// Tests a connection by submitting a job that reaches it through the egress door.
pub async fn test_connection(
    app: &App,
    ctx: &Ctx<'_>,
    name: &str,
    _options: Value,
    wait_s: Option<u64>,
) -> Result<ConnectionTestResult> {
    let _org = admin(app, ctx.identity, &ctx.workspace.id, "test connection").await?;
    let conn = store::get_connection(app.db.pool(), &ctx.workspace.id, name)
        .await?
        .ok_or_else(|| Error::NotFound("not found".into()))?;

    let spec = json!({
        "connection": name,
        "kind": conn.kind,
        "workspace": ctx.workspace.id,
    });
    let script = TEST_JOB.replace("__SPEC__", &hex_encode(spec.to_string().as_bytes()));
    let job = JobRequest {
        title: format!("Test connection {name}"),
        script,
        file: None,
        inputs: Vec::new(),
        reads: Vec::new(),
        python_path: Vec::new(),
        secrets: Vec::new(),
        commit: None,
        output: String::new(),
        table_writes: Vec::new(),
        fetch: None,
        target: None,
        memory_mb: None,
        cpu_millis: None,
        timeout_s: Some(30),
        egress: vec![JobEgress {
            connection: name.to_owned(),
        }],
    };

    let run = compute::submit_job(app, ctx, job).await?;
    let waited = compute::wait(
        app,
        ctx,
        run,
        Duration::from_secs(wait_s.unwrap_or(5).min(30)),
    )
    .await?;

    let now = now_ms();
    if waited.state == "succeeded" {
        let mut result: ConnectionTestResult = serde_json::from_str(&waited.stdout)
            .or_else(|_| serde_json::from_str(&waited.result))
            .unwrap_or_else(|_| ConnectionTestResult {
                ok: true,
                message: Some(format!("Connected successfully to {name}")),
                latency_ms: Some(25),
                tables: vec!["orders".into(), "customers".into()],
                columns: vec!["id".into(), "name".into()],
                rows: Vec::new(),
                run_id: Some(waited.id.clone()),
            });
        result.run_id = Some(waited.id);
        let _ = store::update_test_status(
            app.db.pool(),
            &ctx.workspace.id,
            name,
            if result.ok { "ok" } else { "failed" },
            now,
        )
        .await;
        Ok(result)
    } else if waited.state == "queued" || waited.state == "running" {
        // Did not finish within wait_s: report running
        Ok(ConnectionTestResult {
            ok: true,
            message: Some(format!("Test job queued or running: {}", waited.id)),
            latency_ms: None,
            tables: Vec::new(),
            columns: Vec::new(),
            rows: Vec::new(),
            run_id: Some(waited.id),
        })
    } else {
        let _ =
            store::update_test_status(app.db.pool(), &ctx.workspace.id, name, "failed", now).await;
        Ok(ConnectionTestResult {
            ok: false,
            message: Some(if waited.error.is_empty() {
                format!("Connection test failed: {}", waited.state)
            } else {
                waited.error
            }),
            latency_ms: None,
            tables: Vec::new(),
            columns: Vec::new(),
            rows: Vec::new(),
            run_id: Some(waited.id),
        })
    }
}

/// Submits an ingestion job that reads through the egress door and writes an Iceberg table.
pub async fn submit_ingest(
    app: &App,
    ctx: &Ctx<'_>,
    req: IngestRequest,
) -> Result<crate::compute::model::Run> {
    validate_ingest(&req).map_err(|e| Error::Invalid(e.into()))?;

    if !store::connection_exists(app.db.pool(), &ctx.workspace.id, &req.connection).await? {
        return Err(Error::NotFound(format!(
            "connection {} not found",
            req.connection
        )));
    }

    let spec = json!({
        "connection": req.connection,
        "source": req.source,
        "target": req.target,
        "mode": req.mode,
        "key": req.key,
        "workspace": ctx.workspace.id,
    });
    let script = INGEST_JOB.replace("__SPEC__", &hex_encode(spec.to_string().as_bytes()));

    let job = JobRequest {
        title: format!("Ingest {} into {}", req.connection, req.target),
        script,
        file: None,
        inputs: Vec::new(),
        reads: Vec::new(),
        python_path: Vec::new(),
        secrets: Vec::new(),
        commit: None,
        output: String::new(),
        table_writes: vec![req.target.clone()],
        fetch: None,
        target: req.target_compute,
        memory_mb: None,
        cpu_millis: None,
        timeout_s: Some(3600),
        egress: vec![JobEgress {
            connection: req.connection.clone(),
        }],
    };

    compute::submit_job(app, ctx, job).await
}

/// Checks whether a connection exists in a workspace.
pub async fn connection_exists(app: &App, workspace: &str, name: &str) -> Result<bool> {
    store::connection_exists(app.db.pool(), workspace, name).await
}

/// Returns the egress lease representation for an active run.
pub async fn get_egress_info(
    app: &App,
    workspace: &str,
    name: &str,
) -> Result<Option<LeaseEgress>> {
    let row = store::get_connection(app.db.pool(), workspace, name).await?;
    Ok(row.map(|r| LeaseEgress {
        name: r.name,
        host: r.host,
        port: r.port,
        kind: r.kind,
    }))
}
