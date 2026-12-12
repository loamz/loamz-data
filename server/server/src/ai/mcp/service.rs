//! Present existing Data services as tools under the current request's identity.

use std::time::Duration;

use axum::http::request::Parts;
use rmcp::{
    ErrorData, RoleServer, ServerHandler,
    model::{
        CallToolRequestParams, CallToolResponse, CallToolResult, Implementation, ListToolsResult,
        PaginatedRequestParams, ProtocolVersion, ServerCapabilities, ServerConfig, Tool,
    },
    service::RequestContext,
};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use tracing::Instrument as _;

use super::{api::Caller, model};
use crate::{
    compute::{
        functions, knowledge,
        model::{Run, is_terminal},
        pipelines,
        service::{self as compute, Ctx, SqlRequest},
    },
    governance::{
        audit::{model::Who, service as audit},
        catalogs::{
            model::{Kind, valid_name},
            service::{self as catalogs, SearchRequest},
        },
        iam::service as iam,
        workspaces::service as workspaces,
    },
    kernel::{
        authz::Privilege,
        error::{Error, Result},
        new_id,
    },
};

const ARGUMENT_LIMIT: usize = 64 * 1024;
const RESULT_LIMIT: usize = 256 * 1024;

pub(super) struct Handler;

impl ServerHandler for Handler {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_protocol_version(ProtocolVersion::V_2025_11_25)
            .with_server_info(Implementation::new("loamz-data", env!("CARGO_PKG_VERSION")))
    }

    async fn list_tools(
        &self,
        page: Option<PaginatedRequestParams>,
        context: RequestContext<RoleServer>,
    ) -> std::result::Result<ListToolsResult, ErrorData> {
        let caller = caller(&context)?;
        if page.is_some_and(|page| page.cursor.is_some()) {
            return Err(ErrorData::invalid_params("unknown tools cursor", None));
        }
        list(caller)
            .await
            .map(ListToolsResult::with_all_items)
            .map_err(|_| ErrorData::internal_error("could not list tools", None))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> std::result::Result<CallToolResponse, ErrorData> {
        let caller = caller(&context)?;
        let args = Value::Object(request.arguments.unwrap_or_default());
        let outcome = audited_call(caller, &request.name, args).await;
        let result = match outcome {
            Ok(value) if run_failed(&value) => CallToolResult::structured_error(value),
            Ok(value) => CallToolResult::structured(value),
            Err(error) => {
                let (status, message) = public_error(&error);
                CallToolResult::structured_error(json!({"status":status, "message":message}))
            }
        };
        Ok(result.into())
    }
}

fn caller(context: &RequestContext<RoleServer>) -> std::result::Result<&Caller, ErrorData> {
    context
        .extensions
        .get::<Parts>()
        .and_then(|parts| parts.extensions.get::<std::sync::Arc<Caller>>())
        .map(std::sync::Arc::as_ref)
        .ok_or_else(|| ErrorData::invalid_request("a workspace identity is required", None))
}

fn run_failed(value: &Value) -> bool {
    matches!(
        value["state"].as_str(),
        Some("failed" | "cancelled" | "timed_out")
    )
}

async fn audited_call(caller: &Caller, name: &str, args: Value) -> Result<Value> {
    let ctx = &caller.ctx;
    // Unknown names are caller input, so record only the tool category.
    let category = match name {
        model::CATALOG => model::CATALOG,
        model::SQL => model::SQL,
        model::KNOWLEDGE => model::KNOWLEDGE,
        model::PIPELINE => model::PIPELINE,
        _ => "function",
    };
    let call_id = new_id();
    let span = tracing::info_span!(
        "mcp.call",
        workspace = %ctx.workspace.id,
        tool = category,
        call_id = %call_id,
        status = tracing::field::Empty
    );
    let outcome = async {
        audit::record(
            &caller.app,
            ctx.org(),
            &Who::of(&ctx.identity),
            "mcp.call",
            &format!(
                "workspace {} tool {category} call {call_id}",
                ctx.workspace.id
            ),
            "requested",
        )
        .await?;
        if encoded_size(&args)? > ARGUMENT_LIMIT {
            return Err(Error::TooLarge);
        }
        let result = dispatch(caller, name, args).await?;
        if encoded_size(&result)? > RESULT_LIMIT {
            return Err(Error::TooLarge);
        }
        Ok(result)
    }
    .instrument(span.clone())
    .await;
    let status = match &outcome {
        Ok(value) if run_failed(value) => 500,
        Ok(_) => 200,
        Err(error) => public_error(error).0,
    };
    span.record("status", status);
    tracing::info!(parent: &span, status, "MCP tool finished");
    outcome
}

fn encoded_size(value: &Value) -> Result<usize> {
    serde_json::to_vec(value)
        .map(|bytes| bytes.len())
        .map_err(|_| Error::Internal("could not encode tool data".into()))
}

fn public_error(error: &Error) -> (u16, &'static str) {
    match error {
        Error::NotFound(_) | Error::Denied(_) => (404, "not found"),
        Error::Invalid(_) | Error::Unsupported(_) => (400, "invalid tool arguments or operation"),
        Error::Conflict(_) => (409, "the operation cannot run in its current state"),
        Error::TooLarge => (413, "tool arguments or result exceed the byte limit"),
        Error::TooManyRequests(_) | Error::RateLimited(_) => (429, "the work limit was reached"),
        Error::Unavailable(_) | Error::GatewayTimeout(_) => (503, "the service is unavailable"),
        _ => (500, "the tool could not finish"),
    }
}

async fn list(caller: &Caller) -> Result<Vec<Tool>> {
    let app = &caller.app;
    let ctx = &caller.ctx;
    let mut tools = Vec::new();
    for name in [
        model::CATALOG,
        model::SQL,
        model::KNOWLEDGE,
        model::PIPELINE,
    ] {
        let allowed = match name {
            model::SQL => {
                workspaces::entitled(
                    app,
                    &ctx.identity,
                    &ctx.workspace.id,
                    ctx.standing,
                    "sql-access",
                )
                .await?
            }
            model::KNOWLEDGE => may_search_knowledge(caller).await?,
            model::PIPELINE => !pipelines::service::access(app, ctx).await?.run.is_empty(),
            _ => true,
        };
        if allowed && let Some((description, schema)) = model::descriptor(name) {
            tools.push(tool(name.to_owned(), description.to_owned(), &schema)?);
        }
    }
    for function in functions::service::list(app, ctx).await? {
        let schema = serde_json::to_value(function.input_schema)
            .map_err(|_| Error::Internal("could not encode the function tool schema".into()))?;
        tools.push(tool(function.name, function.description, &schema)?);
    }
    Ok(tools)
}

fn tool(name: String, description: String, schema: &Value) -> Result<Tool> {
    let schema = schema
        .as_object()
        .ok_or_else(|| Error::Internal("invalid tool input schema".into()))?;
    Ok(Tool::new(name, description, schema.clone()))
}

async fn may_search_knowledge(caller: &Caller) -> Result<bool> {
    let app = &caller.app;
    let ctx = &caller.ctx;
    let candidates = catalogs::search(
        app,
        &ctx.workspace.id,
        ctx.org(),
        &ctx.sides,
        SearchRequest {
            q: None,
            kind: Some(Kind::KnowledgeBase.as_str().into()),
            tag: None,
            owner: None,
            limit: Some(100),
        },
    )
    .await?;
    for (entry, _) in candidates {
        if may(caller, &entry.id, Privilege::Select).await? {
            return Ok(true);
        }
    }
    Ok(false)
}

async fn may(caller: &Caller, id: &str, need: Privilege) -> Result<bool> {
    let app = &caller.app;
    let ctx = &caller.ctx;
    let (_, target) = match catalogs::target_in(app, &ctx.workspace.id, ctx.org(), id).await {
        Ok(item) => item,
        Err(Error::NotFound(_)) => return Ok(false),
        Err(error) => return Err(error),
    };
    iam::may(app, &ctx.identity, ctx.org(), &ctx.sides, need, &target).await
}

fn input<T: DeserializeOwned>(args: Value) -> Result<T> {
    serde_json::from_value(args).map_err(|_| Error::Invalid("invalid tool arguments".into()))
}

async fn dispatch(caller: &Caller, name: &str, args: Value) -> Result<Value> {
    let app = &caller.app;
    let ctx = &caller.ctx;
    match name {
        model::CATALOG => list_catalog(caller, input(args)?).await,
        model::SQL => sql(caller, input(args)?).await,
        model::KNOWLEDGE => {
            let args: model::KnowledgeInput = input(args)?;
            let found = knowledge::service::search(
                app,
                ctx,
                &args.id,
                knowledge::service::SearchRequest {
                    query: args.query,
                    strategy: "auto".into(),
                    k: args.k.unwrap_or(10),
                    path_prefix: String::new(),
                },
            )
            .await?;
            serde_json::to_value(found)
                .map_err(|_| Error::Internal("could not encode knowledge search".into()))
        }
        model::PIPELINE => {
            let args: model::PipelineInput = input(args)?;
            let run = pipelines::overview::run(app, ctx, &args.id).await?;
            serde_json::to_value(run)
                .map_err(|_| Error::Internal("could not encode the pipeline run".into()))
        }
        _ => function(caller, name, &args).await,
    }
}

async fn list_catalog(caller: &Caller, args: model::CatalogInput) -> Result<Value> {
    let app = &caller.app;
    let ctx = &caller.ctx;
    let mut items = Vec::new();
    for entry in catalogs::list(
        app,
        &ctx.identity,
        &ctx.workspace.id,
        ctx.org(),
        &ctx.sides,
        &args.parent_id,
    )
    .await?
    {
        if may(caller, &entry.id, Privilege::Browse).await? {
            items.push(json!({"id":entry.id,"name":entry.name,"kind":entry.kind.as_str()}));
            if items.len() == model::CATALOG_LIMIT {
                break;
            }
        }
    }
    Ok(json!({"items":items}))
}

fn compute_context(caller: &Caller) -> Ctx<'_> {
    let ctx = &caller.ctx;
    Ctx {
        identity: &ctx.identity,
        workspace: &ctx.workspace,
        standing: ctx.standing,
        sides: &ctx.sides,

        pipeline_run: None,
        function_call: None,
    }
}

async fn sql(caller: &Caller, args: model::SqlInput) -> Result<Value> {
    let app = &caller.app;
    let ctx = compute_context(caller);
    let limit = args
        .limit
        .unwrap_or(model::ROW_LIMIT)
        .clamp(1, model::ROW_LIMIT);
    let request = SqlRequest {
        sql: args.sql,
        limit: Some(limit),
        target: None,
        export: false,
        save: None,
        idempotency_key: None,
    };
    let run = compute::submit_sql(app, &ctx, request).await?;
    let run = compute::wait(app, &ctx, run, Duration::from_secs(25)).await?;
    let mut payload = run_result(app, &ctx, &run).await?;
    if let Some(rows) = payload["result"]["rows"].as_array_mut() {
        rows.truncate(usize::try_from(limit).unwrap_or_default());
    }
    Ok(payload)
}

async fn function(caller: &Caller, name: &str, args: &Value) -> Result<Value> {
    let app = &caller.app;
    let ctx = &caller.ctx;
    let path: Vec<_> = name.splitn(4, '.').map(str::to_owned).collect();
    if path.len() != 3 || !path.iter().all(|part| valid_name(part)) {
        return Err(Error::NotFound("not found".into()));
    }
    let (entry, _) = catalogs::resolve(app, &ctx.workspace.id, ctx.org(), &path).await?;
    if entry.kind != Kind::Function {
        return Err(Error::NotFound("not found".into()));
    }
    let run = functions::service::submit(app, ctx, &entry.id, args).await?;
    let compute_ctx = compute_context(caller);
    let run = compute::wait(app, &compute_ctx, run, Duration::from_secs(25)).await?;
    if is_terminal(&run.state) {
        functions::service::prepare(app, ctx, &entry.id, args).await?;
    }
    run_result(app, &compute_ctx, &run).await
}

async fn run_result(app: &crate::kernel::state::App, ctx: &Ctx<'_>, run: &Run) -> Result<Value> {
    if is_terminal(&run.state) {
        compute::require_detail(app, ctx, run).await?;
    }
    let result: Value = serde_json::from_str(&run.result).unwrap_or_default();
    Ok(json!({"id":run.id,"state":run.state,"result":result}))
}
