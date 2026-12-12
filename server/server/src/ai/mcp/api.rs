//! Authenticate each HTTP request before handing it to the MCP SDK.

use std::sync::Arc;

use axum::{
    body::Body,
    extract::{Request, State},
    http::{HeaderValue, Method, StatusCode, header},
    response::{IntoResponse, Response},
};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use hmac::{Hmac, Mac};
use rmcp::transport::streamable_http_server::{
    StreamableHttpServerConfig, StreamableHttpService, session::local::LocalSessionManager,
};
use serde_json::Value;
use sha2::Sha256;
use tokio::sync::Semaphore;
use utoipa::{OpenApi, ToSchema};

use super::service::Handler;
use crate::{
    governance::context::WsCtx,
    kernel::{
        auth::Kind,
        error::{Error, Result},
        http::Routes,
        new_secret,
        openapi::{Problem, Signed},
        state::Shared,
    },
};

const PATH: &str = "/api/v1/workspaces/{ws}/mcp";
const SESSION: &str = "mcp-session-id";
const MAX_SESSIONS: usize = 256;

struct Door {
    sdk: StreamableHttpService<Handler, LocalSessionManager>,
    sessions: Arc<LocalSessionManager>,
    initializing: Semaphore,
    key: String,
}

/// Request-local authorization for the SDK handler. No bearer token reaches the SDK.
pub(super) struct Caller {
    pub app: Shared,
    pub ctx: WsCtx,
}

impl Door {
    fn new() -> Self {
        let sessions = Arc::new(LocalSessionManager::default());
        let mut config = StreamableHttpServerConfig::default()
            .enforce_origin_validation()
            .with_max_request_body_bytes(128 * 1024);
        if let Ok(hosts) = std::env::var("LOAMZ_DATA_MCP_HOSTS") {
            let hosts: Vec<_> = hosts
                .split(',')
                .map(str::trim)
                .filter(|host| !host.is_empty())
                .collect();
            if !hosts.is_empty() {
                config = config.with_allowed_hosts(hosts);
            }
        }
        let sdk = StreamableHttpService::new(|| Ok(Handler), sessions.clone(), config);
        Self {
            sdk,
            sessions,
            initializing: Semaphore::new(8),
            key: new_secret(""),
        }
    }

    fn binding(&self, session: &str, ctx: &WsCtx) -> Result<Hmac<Sha256>> {
        let mut mac = Hmac::new_from_slice(self.key.as_bytes())
            .map_err(|_| Error::Internal("could not sign MCP session".into()))?;
        for part in [
            session,
            ctx.org(),
            &ctx.workspace.id,
            &ctx.identity.subject,
            &ctx.identity.client,
            ctx.identity.actor.as_deref().unwrap_or(""),
        ] {
            mac.update(&(part.len() as u64).to_be_bytes());
            mac.update(part.as_bytes());
        }
        Ok(mac)
    }

    async fn dispatch(&self, app: Shared, ctx: WsCtx, mut request: Request) -> Result<Response> {
        let hidden = || Error::NotFound("no such MCP session".into());
        if ctx.identity.kind != Kind::Person || ctx.identity.is_editor() {
            return Err(hidden());
        }
        if request.headers().contains_key(header::ORIGIN) {
            return Ok(StatusCode::FORBIDDEN.into_response());
        }
        if request.method() == Method::GET {
            return Ok((
                StatusCode::METHOD_NOT_ALLOWED,
                [(header::ALLOW, "POST, DELETE")],
            )
                .into_response());
        }

        let incoming = request.headers_mut().remove(SESSION);
        let _initializing = if incoming.is_none() && request.method() == Method::POST {
            let permit = self
                .initializing
                .try_acquire()
                .map_err(|_| Error::TooManyRequests("too many MCP sessions are opening".into()))?;
            if self.sessions.sessions.read().await.len() >= MAX_SESSIONS {
                return Err(Error::TooManyRequests(
                    "too many MCP sessions are open".into(),
                ));
            }
            Some(permit)
        } else {
            None
        };
        if let Some(value) = incoming {
            let (session, signature) = value
                .to_str()
                .ok()
                .filter(|value| value.len() <= 128)
                .and_then(|value| value.split_once('.'))
                .ok_or_else(hidden)?;
            let signature = URL_SAFE_NO_PAD.decode(signature).map_err(|_| hidden())?;
            self.binding(session, &ctx)?
                .verify_slice(&signature)
                .map_err(|_| hidden())?;
            request.headers_mut().insert(
                SESSION,
                HeaderValue::from_str(session).map_err(|_| hidden())?,
            );
        }

        request.headers_mut().remove(header::AUTHORIZATION);
        let caller = Arc::new(Caller { app, ctx });
        request.extensions_mut().insert(caller.clone());
        let mut response = self.sdk.handle(request).await.map(Body::new);
        if let Some(session) = response.headers_mut().remove(SESSION) {
            let session = session
                .to_str()
                .map_err(|_| Error::Internal("invalid SDK session id".into()))?;
            let signature =
                URL_SAFE_NO_PAD.encode(self.binding(session, &caller.ctx)?.finalize().into_bytes());
            let scoped = HeaderValue::from_str(&format!("{session}.{signature}"))
                .map_err(|_| Error::Internal("invalid scoped MCP session id".into()))?;
            response.headers_mut().insert(SESSION, scoped);
        }
        response
            .headers_mut()
            .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
        Ok(response)
    }
}

/// An MCP request or notification using JSON-RPC 2.0.
#[derive(ToSchema)]
#[allow(dead_code)]
struct McpMessage {
    jsonrpc: String,
    id: Option<Value>,
    method: String,
    params: Option<std::collections::BTreeMap<String, Value>>,
}

/// A JSON-RPC reply. The result depends on the MCP method and the tool.
#[derive(ToSchema)]
#[allow(dead_code)]
struct McpReply {
    jsonrpc: String,
    id: Value,
    result: Option<Value>,
    error: Option<McpError>,
}

#[derive(ToSchema)]
#[allow(dead_code)]
struct McpError {
    code: i64,
    message: String,
    data: Option<Value>,
}

#[utoipa::path(
    post, path = "/api/v1/workspaces/{ws}/mcp", operation_id = "mcp_message", tag = "mcp",
    params(("ws" = String, Path, description = "The workspace id."),
           ("Mcp-Session-Id" = Option<String>, Header, description = "Use the returned session id on later messages."),
           ("MCP-Protocol-Version" = Option<String>, Header, description = "The negotiated protocol version.")),
    request_body = McpMessage,
    summary = "Send an MCP message.",
    responses(
        (status = 200, description = "An MCP JSON-RPC result.",
            content((McpReply = "application/json"), (String = "text/event-stream")),
            headers(("Mcp-Session-Id" = String, description = "The scoped session id on initialization."))),
        (status = 202, description = "Notification accepted."),
        Signed,
        (status = 403, description = "The HTTP origin or host is refused."),
        (status = 413, description = "The MCP request exceeds the body limit."),
        (status = 429, description = "Too many sessions.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn message(door: &Door, app: Shared, ctx: WsCtx, request: Request) -> Result<Response> {
    door.dispatch(app, ctx, request).await
}

#[utoipa::path(
    delete, path = "/api/v1/workspaces/{ws}/mcp", operation_id = "mcp_close", tag = "mcp",
    params(("ws" = String, Path, description = "The workspace id."),
           ("Mcp-Session-Id" = String, Header, description = "The session to close.")),
    summary = "Close the MCP session.",
    responses((status = 202, description = "Session closed."), Signed)
)]
async fn close(door: &Door, app: Shared, ctx: WsCtx, request: Request) -> Result<Response> {
    door.dispatch(app, ctx, request).await
}

#[must_use]
pub fn routes() -> Routes {
    let door = Arc::new(Door::new());
    let posts = door.clone();
    let reads = door.clone();
    Routes::new()
        .post(
            PATH,
            move |State(app): State<Shared>, ctx: WsCtx, request: Request| {
                let door = posts.clone();
                async move { message(&door, app, ctx, request).await }
            },
        )
        .get(
            PATH,
            move |State(app): State<Shared>, ctx: WsCtx, request: Request| {
                let door = reads.clone();
                async move { door.dispatch(app, ctx, request).await }
            },
        )
        .delete(
            PATH,
            move |State(app): State<Shared>, ctx: WsCtx, request: Request| {
                let door = door.clone();
                async move { close(&door, app, ctx, request).await }
            },
        )
}

#[derive(OpenApi)]
#[openapi(paths(message, close), components(schemas(Problem)))]
pub struct Doc;
