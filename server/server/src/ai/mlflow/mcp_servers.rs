//! MCP servers registry (`Kind::McpServer`) over `MLflow`'s `/api/3.0/mlflow/mcp-servers` API.
//! Refuses server-side URL fetching and never stores credentials.

use reqwest::Method;
use serde_json::{Value, json};

use super::{
    model::{self, MAX_PAGES, MAX_SEARCH, Op, PAGE},
    service::{missing, query_of, send, text},
    store,
};
use crate::{
    governance::{
        audit::{model::Who, service as audit, service::Uow},
        catalogs::{
            model::{Draft, Kind, Securable},
            service as catalogs,
        },
        context::WsCtx,
        iam::service as iam,
        lineage::service as lineage,
    },
    kernel::{
        authz::{Privilege, Target},
        error::{Error, Result},
        state::App,
    },
};

const PREFIX: &str = "api/3.0/mlflow/mcp-servers";
const DATA_MCP_NAME: &str = "loamz.data/mcp";
const DATA_MCP_ENDPOINT_ID: &str = "loamz-data-mcp";

fn data_mcp_endpoint(ctx: &WsCtx) -> Value {
    json!({
        "id": DATA_MCP_ENDPOINT_ID,
        "server_name": DATA_MCP_NAME,
        "url": format!("/api/v1/workspaces/{}/mcp", ctx.workspace.id),
        "transport_type": "streamable-http",
        "workspace": ctx.workspace.id,
        "server_version": "1.0.0",
    })
}

fn data_mcp_version(ctx: &WsCtx) -> Value {
    let url = format!("/api/v1/workspaces/{}/mcp", ctx.workspace.id);
    json!({
        "name": DATA_MCP_NAME,
        "version": "1.0.0",
        "workspace": ctx.workspace.id,
        "status": "active",
        "server_json": {
            "name": DATA_MCP_NAME,
            "version": "1.0.0",
            "title": "Loamz Data MCP",
            "description": "Built-in Loamz Data MCP server for this workspace",
            "remotes": [{"type": "streamable-http", "url": url}],
        },
        "aliases": [],
        "tags": {"builtin": "true"},
    })
}

fn data_mcp_server(ctx: &WsCtx) -> Value {
    json!({
        "name": DATA_MCP_NAME,
        "display_name": "Loamz Data MCP",
        "description": "Built-in Loamz Data MCP server for this workspace",
        "icons": [],
        "workspace": ctx.workspace.id,
        "status": "active",
        "access_endpoints": [data_mcp_endpoint(ctx)],
        "latest_version": "1.0.0",
        "aliases": [],
        "tags": {"builtin": "true"},
        "allowed_actions": ["READ", "USE"],
    })
}

fn kept(ctx: &WsCtx, public: &str) -> String {
    super::native::up_name(&ctx.workspace.id, public)
}

fn show_field(ctx: &WsCtx, v: &mut Value, field: &str) {
    if let Some(up) = v[field].as_str()
        && let Some(public) = super::native::shown_name(&ctx.workspace.id, up)
    {
        v[field] = json!(public);
    }
}

fn show_list(ctx: &WsCtx, v: &mut Value, list_key: &str, field: &str) {
    if let Some(items) = v[list_key].as_array_mut() {
        for item in items {
            show_field(ctx, item, field);
        }
    }
}

pub(super) fn reject_credentials(v: &Value) -> Result<()> {
    match v {
        Value::Object(map) => {
            for (k, val) in map {
                let lower = k.to_ascii_lowercase();
                if matches!(
                    lower.as_str(),
                    "headers"
                        | "header"
                        | "token"
                        | "tokens"
                        | "password"
                        | "passwords"
                        | "authorization"
                        | "api_key"
                        | "apikey"
                        | "secret"
                        | "secrets"
                        | "credentials"
                        | "bearer"
                ) {
                    return Err(Error::Invalid(
                        "credentials must not be stored in the MCP server registry".into(),
                    ));
                }
                reject_credentials(val)?;
            }
        }
        Value::Array(items) => {
            for item in items {
                reject_credentials(item)?;
            }
        }
        _ => {}
    }
    Ok(())
}

fn reject_fetch(v: &Value) -> Result<()> {
    match v {
        Value::Object(map) => {
            for (k, val) in map {
                let lower = k.to_ascii_lowercase();
                if matches!(
                    lower.as_str(),
                    "register_from_url" | "discover_tools" | "refresh_tools" | "fetch"
                ) && !val.is_null()
                    && val.as_bool() != Some(false)
                {
                    return Err(Error::Invalid(
                        "server-side URL fetching is not allowed".into(),
                    ));
                }
                reject_fetch(val)?;
            }
        }
        Value::Array(items) => {
            for item in items {
                reject_fetch(item)?;
            }
        }
        _ => {}
    }
    Ok(())
}

fn name_and_tail_in_path(path: &str) -> Result<(&str, &str)> {
    let rest = path
        .strip_prefix("api/3.0/mlflow/mcp-servers/")
        .ok_or_else(missing)?;
    let (name, _) = model::split_mcp_path(rest).ok_or_else(missing)?;
    let tail = &rest[name.len()..];
    Ok((name, tail))
}

fn upstream_path(ctx: &WsCtx, given: &str, tail: &str) -> String {
    format!("{PREFIX}/{}{tail}", kept(ctx, given))
}

async fn quietly_may(app: &App, ctx: &WsCtx, need: Privilege, target: &Target) -> Result<bool> {
    match iam::may(
        app,
        &ctx.identity,
        &ctx.workspace.org_id,
        &ctx.sides,
        need,
        target,
    )
    .await
    {
        Ok(b) => Ok(b),
        Err(Error::NotFound(_)) => Ok(false),
        Err(e) => Err(e),
    }
}

async fn server_for(app: &App, ctx: &WsCtx, given: &str, need: Privilege) -> Result<Securable> {
    let parts = model::parse_mcp_name(given).ok_or_else(missing)?;
    let path: Vec<String> = parts.to_vec();
    let (entry, target) =
        catalogs::resolve(app, &ctx.workspace.id, &ctx.workspace.org_id, &path).await?;
    if entry.kind != Kind::McpServer {
        return Err(missing());
    }
    iam::require(
        app,
        &ctx.identity,
        &ctx.workspace.org_id,
        &ctx.sides,
        need,
        &target,
    )
    .await?;
    Ok(entry)
}

fn allow_fields(v: &Value, allowed: &[&str], label: &str) -> Result<()> {
    let Some(obj) = v.as_object() else {
        return Err(Error::Invalid(format!("{label} must be a JSON object")));
    };
    for k in obj.keys() {
        if !allowed.contains(&k.as_str()) {
            return Err(Error::Invalid(format!("unknown field `{k}` in {label}")));
        }
    }
    Ok(())
}

fn validate_server_json(sj: &Value) -> Result<()> {
    if sj.get("server").is_some() {
        return Err(Error::Invalid(
            "server_json.server envelope is not allowed".into(),
        ));
    }
    allow_fields(
        sj,
        &[
            "name",
            "version",
            "title",
            "description",
            "icons",
            "packages",
            "remotes",
            "repository",
            "websiteUrl",
            "_meta",
        ],
        "ServerJSONPayload",
    )?;
    if let Some(pkgs) = sj["packages"].as_array() {
        for pkg in pkgs {
            allow_fields(
                pkg,
                &[
                    "registryType",
                    "identifier",
                    "transport",
                    "registryBaseUrl",
                    "version",
                    "environmentVariables",
                ],
                "ServerJSONPackagePayload",
            )?;
            if let Some(envs) = pkg["environmentVariables"].as_array() {
                for env in envs {
                    allow_fields(
                        env,
                        &["name", "description", "isRequired", "isSecret"],
                        "ServerJSONEnvironmentVariablePayload",
                    )?;
                    if !env["isSecret"].is_null() && !env["isSecret"].is_boolean() {
                        return Err(Error::Invalid("isSecret must be a boolean".into()));
                    }
                }
            }
        }
    }
    if let Some(remotes) = sj["remotes"].as_array() {
        for r in remotes {
            allow_fields(r, &["type", "url"], "ServerJSONRemotePayload")?;
        }
    }
    if let Some(repo) = sj.get("repository").filter(|v| !v.is_null()) {
        allow_fields(
            repo,
            &["url", "source", "id", "subfolder"],
            "ServerJSONRepositoryPayload",
        )?;
    }
    Ok(())
}

fn validate_mcp_body(op: Op, body: &Value) -> Result<()> {
    if body.is_null() {
        return Ok(());
    }
    reject_credentials(body)?;
    reject_fetch(body)?;
    match op {
        Op::McpServerCreate => allow_fields(
            body,
            &["name", "description", "icons"],
            "CreateMCPServerRequest",
        ),
        Op::McpServerUpdate => allow_fields(
            body,
            &["display_name", "description", "icons"],
            "UpdateMCPServerRequest",
        ),
        Op::McpServerVersionCreate => {
            allow_fields(
                body,
                &[
                    "server_json",
                    "status",
                    "source",
                    "tools",
                    "connect_options",
                ],
                "CreateMCPServerVersionRequest",
            )?;
            validate_server_json(&body["server_json"])?;
            if let Some(tools) = body["tools"].as_array() {
                for t in tools {
                    allow_fields(
                        t,
                        &[
                            "name",
                            "title",
                            "description",
                            "inputSchema",
                            "outputSchema",
                            "annotations",
                            "icons",
                            "execution",
                        ],
                        "MCPToolRequestPayload",
                    )?;
                }
            }
            if let Some(opts) = body["connect_options"].as_object() {
                for opt in opts.values() {
                    allow_fields(opt, &["hidden"], "ConnectOptionSettings")?;
                }
            }
            Ok(())
        }
        Op::McpServerEndpointCreate | Op::McpServerEndpointUpdate => allow_fields(
            body,
            &["server_version", "server_alias", "url", "transport_type"],
            "MCPAccessEndpointRequest",
        ),
        Op::McpServerAliasSet => allow_fields(body, &["alias", "version"], "SetAliasRequest"),
        Op::McpServerSetTag | Op::McpServerVersionSetTag => {
            allow_fields(body, &["key", "value"], "SetTagRequest")
        }
        _ => Ok(()),
    }
}

async fn record_audit(app: &App, ctx: &WsCtx, action: &str, target: String) -> Result<()> {
    audit::record(
        app,
        &ctx.workspace.org_id,
        &Who::of(&ctx.identity),
        action,
        &target,
        "ok",
    )
    .await
}

pub(super) async fn handle(
    app: &App,
    ctx: &WsCtx,
    op: Op,
    path: &str,
    query: &[(String, String)],
    body: &Value,
) -> Result<Value> {
    validate_mcp_body(op, body)?;
    match op {
        Op::McpServerCreate => create(app, ctx, body).await,
        Op::McpServerSearch => search(app, ctx, query).await,
        Op::McpServerEndpointSearchAll => search_all_endpoints(app, ctx, query).await,
        Op::McpServerVersionCreate => {
            let (given, tail) = name_and_tail_in_path(path)?;
            if given == DATA_MCP_NAME {
                return Err(Error::Invalid(
                    "the built-in Loamz Data MCP server cannot be modified".into(),
                ));
            }
            version_create(app, ctx, given, tail, body).await
        }
        Op::McpServerDelete => {
            let (given, _) = name_and_tail_in_path(path)?;
            if given == DATA_MCP_NAME {
                return Err(Error::Invalid(
                    "the built-in Loamz Data MCP server cannot be deleted".into(),
                ));
            }
            delete(app, ctx, given).await
        }
        Op::McpServerGet
        | Op::McpServerVersionSearch
        | Op::McpServerVersionGet
        | Op::McpServerEndpointSearch
        | Op::McpServerEndpointGet
        | Op::McpServerAliasGet => handle_read(app, ctx, op, path, query).await,
        Op::McpServerUpdate
        | Op::McpServerVersionDelete
        | Op::McpServerEndpointCreate
        | Op::McpServerEndpointUpdate
        | Op::McpServerEndpointDelete
        | Op::McpServerAliasSet
        | Op::McpServerAliasDelete
        | Op::McpServerSetTag
        | Op::McpServerDeleteTag
        | Op::McpServerVersionSetTag
        | Op::McpServerVersionDeleteTag => handle_write(app, ctx, op, path, body).await,
        _ => Err(missing()),
    }
}

async fn handle_read(
    app: &App,
    ctx: &WsCtx,
    op: Op,
    path: &str,
    query: &[(String, String)],
) -> Result<Value> {
    let (given, tail) = name_and_tail_in_path(path)?;
    if given == DATA_MCP_NAME {
        return Ok(match op {
            Op::McpServerGet => data_mcp_server(ctx),
            Op::McpServerVersionSearch => {
                json!({"mcp_server_versions": [data_mcp_version(ctx)]})
            }
            Op::McpServerVersionGet if tail == "/versions/1.0.0" => data_mcp_version(ctx),
            Op::McpServerEndpointSearch => {
                json!({"mcp_access_endpoints": [data_mcp_endpoint(ctx)]})
            }
            Op::McpServerEndpointGet if tail == format!("/endpoints/{DATA_MCP_ENDPOINT_ID}") => {
                data_mcp_endpoint(ctx)
            }
            _ => return Err(missing()),
        });
    }
    server_for(app, ctx, given, Privilege::Select).await?;
    let up = upstream_path(ctx, given, tail);
    let pairs: Vec<(&str, &str)> = query
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    let mut v = send(app, Method::GET, &up, &pairs, None).await?;
    show_field(ctx, &mut v, "name");
    show_field(ctx, &mut v, "server_name");
    show_list(ctx, &mut v, "mcp_server_versions", "name");
    show_list(ctx, &mut v, "mcp_access_endpoints", "server_name");
    Ok(v)
}

async fn handle_write(app: &App, ctx: &WsCtx, op: Op, path: &str, body: &Value) -> Result<Value> {
    let (given, tail) = name_and_tail_in_path(path)?;
    if given == DATA_MCP_NAME {
        return Err(Error::Invalid(
            "the built-in Loamz Data MCP server cannot be modified".into(),
        ));
    }
    let need = if op == Op::McpServerVersionDelete {
        Privilege::Manage
    } else {
        Privilege::Modify
    };
    server_for(app, ctx, given, need).await?;
    let up = upstream_path(ctx, given, tail);
    let method = match op {
        Op::McpServerUpdate | Op::McpServerEndpointUpdate => Method::PATCH,
        Op::McpServerVersionDelete
        | Op::McpServerEndpointDelete
        | Op::McpServerAliasDelete
        | Op::McpServerDeleteTag
        | Op::McpServerVersionDeleteTag => Method::DELETE,
        _ => Method::POST,
    };
    let send_body = if body.is_null() {
        None
    } else {
        let mut b = body.clone();
        if b.get("name").and_then(Value::as_str).is_some() {
            b["name"] = json!(kept(ctx, given));
        }
        Some(b)
    };
    let mut v = send(app, method, &up, &[], send_body.as_ref()).await?;
    let (action, target) = match op {
        Op::McpServerUpdate => ("mlflow.mcp_server.update", given.to_owned()),
        Op::McpServerVersionDelete => (
            "mlflow.mcp_server.version.delete",
            format!("{given} ({tail})"),
        ),
        Op::McpServerEndpointCreate => (
            "mlflow.mcp_server.endpoint.create",
            format!("{given} {}", v["id"].as_str().unwrap_or("")),
        ),
        Op::McpServerEndpointUpdate => (
            "mlflow.mcp_server.endpoint.update",
            format!("{given} ({tail})"),
        ),
        Op::McpServerEndpointDelete => (
            "mlflow.mcp_server.endpoint.delete",
            format!("{given} ({tail})"),
        ),
        Op::McpServerAliasSet => (
            "mlflow.mcp_server.alias.set",
            format!(
                "{given}@{} -> v{}",
                body["alias"].as_str().unwrap_or(""),
                body["version"].as_str().unwrap_or("")
            ),
        ),
        Op::McpServerAliasDelete => (
            "mlflow.mcp_server.alias.delete",
            format!("{given}@{}", tail.rsplit('/').next().unwrap_or("")),
        ),
        Op::McpServerSetTag => (
            "mlflow.mcp_server.tag.set",
            format!("{given} {}", body["key"].as_str().unwrap_or("")),
        ),
        Op::McpServerDeleteTag => (
            "mlflow.mcp_server.tag.delete",
            format!("{given} {}", tail.rsplit('/').next().unwrap_or("")),
        ),
        Op::McpServerVersionSetTag => (
            "mlflow.mcp_server.version.tag.set",
            format!("{given} {}", body["key"].as_str().unwrap_or("")),
        ),
        _ => (
            "mlflow.mcp_server.version.tag.delete",
            format!("{given} {}", tail.rsplit('/').next().unwrap_or("")),
        ),
    };
    record_audit(app, ctx, action, target).await?;
    show_field(ctx, &mut v, "name");
    show_field(ctx, &mut v, "server_name");
    Ok(v)
}

async fn version_create(
    app: &App,
    ctx: &WsCtx,
    given: &str,
    tail: &str,
    body: &Value,
) -> Result<Value> {
    let parts = model::parse_mcp_name(given).ok_or_else(missing)?;
    let org = &ctx.workspace.org_id;
    let full: Vec<String> = parts.to_vec();
    let mut created_schema_id: Option<String> = None;
    if let Ok((entry, target)) = catalogs::resolve(app, &ctx.workspace.id, org, &full).await {
        if entry.kind != Kind::McpServer {
            return Err(missing());
        }
        iam::require(
            app,
            &ctx.identity,
            org,
            &ctx.sides,
            Privilege::Modify,
            &target,
        )
        .await?;
    } else {
        let schema_path = vec![parts[0].clone(), parts[1].clone()];
        let (schema, target) = catalogs::resolve(app, &ctx.workspace.id, org, &schema_path).await?;
        if schema.kind != Kind::Schema {
            return Err(missing());
        }
        iam::require(
            app,
            &ctx.identity,
            org,
            &ctx.sides,
            Privilege::CreateMcpServer,
            &target,
        )
        .await?;
        created_schema_id = Some(schema.id);
    }
    let up = upstream_path(ctx, given, tail);
    let upstream_name = kept(ctx, given);
    let mut b = body.clone();
    if b.get("name").and_then(Value::as_str).is_some() {
        b["name"] = json!(upstream_name);
    }
    if b["server_json"]
        .get("name")
        .and_then(Value::as_str)
        .is_some()
    {
        b["server_json"]["name"] = json!(upstream_name);
    }
    let mut made = send(app, Method::POST, &up, &[], Some(&b)).await?;
    if let Some(schema_id) = created_schema_id {
        let draft = Draft {
            kind: Kind::McpServer,
            parent_id: schema_id,
            name: parts[2].clone(),
            classification: String::new(),
            placement: String::new(),
            consistency: String::new(),
            location: None,
            table: None,
        };
        let entry = catalogs::create(
            app,
            &ctx.identity,
            &ctx.workspace.id,
            org,
            &ctx.sides,
            draft,
        )
        .await?;
        store::insert(
            app.db.pool(),
            &ctx.workspace.id,
            "mcp_server",
            &upstream_name,
            &entry.id,
            &ctx.identity.subject,
        )
        .await?;
    }
    let ver = made["version"].as_str().unwrap_or("1.0.0");
    record_audit(
        app,
        ctx,
        "mlflow.mcp_server.version.create",
        format!("{given} v{ver}"),
    )
    .await?;
    show_field(ctx, &mut made, "name");
    if made["server_json"].is_object() {
        show_field(ctx, &mut made["server_json"], "name");
    }
    Ok(made)
}

async fn create(app: &App, ctx: &WsCtx, body: &Value) -> Result<Value> {
    let given = text(body, "name").ok_or_else(|| Error::Invalid("name it".into()))?;
    let parts = model::parse_mcp_name(given).ok_or_else(missing)?;
    let org = &ctx.workspace.org_id;
    let schema_path = vec![parts[0].clone(), parts[1].clone()];
    let (schema, target) = catalogs::resolve(app, &ctx.workspace.id, org, &schema_path).await?;
    if schema.kind != Kind::Schema {
        return Err(missing());
    }
    iam::require(
        app,
        &ctx.identity,
        org,
        &ctx.sides,
        Privilege::CreateMcpServer,
        &target,
    )
    .await?;
    let full: Vec<String> = parts.to_vec();
    if catalogs::resolve(app, &ctx.workspace.id, org, &full)
        .await
        .is_ok()
    {
        return Err(Error::Conflict(format!("{given} already exists")));
    }
    let upstream_name = kept(ctx, given);
    let mut upstream = body.clone();
    upstream["name"] = json!(upstream_name);
    let mut made = send(app, Method::POST, PREFIX, &[], Some(&upstream)).await?;
    let draft = Draft {
        kind: Kind::McpServer,
        parent_id: schema.id,
        name: parts[2].clone(),
        classification: String::new(),
        placement: String::new(),
        consistency: String::new(),
        location: None,
        table: None,
    };
    match catalogs::create(
        app,
        &ctx.identity,
        &ctx.workspace.id,
        org,
        &ctx.sides,
        draft,
    )
    .await
    {
        Ok(entry) => {
            store::insert(
                app.db.pool(),
                &ctx.workspace.id,
                "mcp_server",
                &upstream_name,
                &entry.id,
                &ctx.identity.subject,
            )
            .await?;
            record_audit(app, ctx, "mlflow.mcp_server.create", given.to_owned()).await?;
            show_field(ctx, &mut made, "name");
            Ok(made)
        }
        Err(e) => {
            let _ = send(
                app,
                Method::DELETE,
                &format!("{PREFIX}/{upstream_name}"),
                &[],
                None,
            )
            .await;
            Err(e)
        }
    }
}

async fn search(app: &App, ctx: &WsCtx, query: &[(String, String)]) -> Result<Value> {
    if query_of(query, "order_by").is_some() || query_of(query, "page_token").is_some() {
        return Err(Error::Invalid(
            "searching MCP servers by order or page is not supported".into(),
        ));
    }
    let want = query_of(query, "max_results")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(100)
        .clamp(1, MAX_SEARCH);
    let filter = query_of(query, "filter_string");
    let mut out: Vec<Value> = vec![data_mcp_server(ctx)];
    if out.len() == want {
        return Ok(json!({"mcp_servers": out}));
    }
    let mut token: Option<String> = None;
    let page = PAGE.to_string();
    for _ in 0..MAX_PAGES {
        let mut pairs: Vec<(&str, &str)> = vec![("max_results", page.as_str())];
        if let Some(f) = filter {
            pairs.push(("filter_string", f));
        }
        if let Some(t) = &token {
            pairs.push(("page_token", t.as_str()));
        }
        let got = send(app, Method::GET, PREFIX, &pairs, None).await?;
        for mut item in got["mcp_servers"].as_array().cloned().unwrap_or_default() {
            let Some(public) = item["name"]
                .as_str()
                .and_then(|n| super::native::shown_name(&ctx.workspace.id, n))
            else {
                continue;
            };
            let Some(parts) = model::parse_mcp_name(&public) else {
                continue;
            };
            let path: Vec<String> = parts.to_vec();
            let Ok((entry, target)) =
                catalogs::resolve(app, &ctx.workspace.id, &ctx.workspace.org_id, &path).await
            else {
                continue;
            };
            if entry.kind != Kind::McpServer
                || !quietly_may(app, ctx, Privilege::Select, &target).await?
            {
                continue;
            }
            show_field(ctx, &mut item, "name");
            out.push(item);
            if out.len() == want {
                return Ok(json!({"mcp_servers": out}));
            }
        }
        token = got["next_page_token"]
            .as_str()
            .filter(|t| !t.is_empty())
            .map(str::to_owned);
        if token.is_none() {
            break;
        }
    }
    Ok(json!({"mcp_servers": out}))
}

async fn search_all_endpoints(app: &App, ctx: &WsCtx, query: &[(String, String)]) -> Result<Value> {
    let pairs: Vec<(&str, &str)> = query
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    let got = send(
        app,
        Method::GET,
        &format!("{PREFIX}/endpoints"),
        &pairs,
        None,
    )
    .await?;
    let mut out: Vec<Value> = vec![data_mcp_endpoint(ctx)];
    for mut item in got["mcp_access_endpoints"]
        .as_array()
        .cloned()
        .unwrap_or_default()
    {
        let Some(public) = item["server_name"]
            .as_str()
            .and_then(|n| super::native::shown_name(&ctx.workspace.id, n))
        else {
            continue;
        };
        let Some(parts) = model::parse_mcp_name(&public) else {
            continue;
        };
        let path: Vec<String> = parts.to_vec();
        let Ok((entry, target)) =
            catalogs::resolve(app, &ctx.workspace.id, &ctx.workspace.org_id, &path).await
        else {
            continue;
        };
        if entry.kind != Kind::McpServer
            || !quietly_may(app, ctx, Privilege::Select, &target).await?
        {
            continue;
        }
        show_field(ctx, &mut item, "server_name");
        out.push(item);
    }
    Ok(json!({"mcp_access_endpoints": out}))
}

async fn delete(app: &App, ctx: &WsCtx, given: &str) -> Result<Value> {
    let entry = server_for(app, ctx, given, Privilege::Manage).await?;
    super::service::forget(app, &entry.id).await?;
    let org = &ctx.workspace.org_id;
    let mut uow = Uow::begin(app).await?;
    iam::forget_securable(&mut uow, org, &entry.id).await?;
    lineage::forget_securable(&mut uow, &entry.id).await?;
    catalogs::remove_row(&mut uow, org, &entry.id).await?;
    uow.commit().await?;
    record_audit(app, ctx, "mlflow.mcp_server.delete", given.to_owned()).await?;
    Ok(json!({}))
}
