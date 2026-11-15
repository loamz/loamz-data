//! API routes for Jupyter kernels.

use std::collections::HashMap;

use axum::{
    Json,
    body::Bytes,
    extract::{Path, Query, State, ws::WebSocketUpgrade},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};

use super::{model::StartKernelRequest, service};
use crate::{
    governance::context::{WsCtx, identity_of},
    kernel::{
        error::{Error, Result},
        http::{Routes, json as body_json},
        state::Shared,
    },
};

async fn start(State(app): State<Shared>, ctx: WsCtx, body: Bytes) -> Result<Response> {
    let req: StartKernelRequest = body_json(&body)?;
    let kernel = service::start_kernel(&app, &ctx, req).await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({
            "id": kernel.id,
            "state": kernel.state,
        })),
    )
        .into_response())
}

async fn list(State(app): State<Shared>, ctx: WsCtx) -> Result<Json<Value>> {
    let items = service::list_kernels(&app, &ctx).await?;
    Ok(Json(json!({ "items": items })))
}

async fn terminate(State(app): State<Shared>, ctx: WsCtx) -> Result<StatusCode> {
    let id = ctx
        .params
        .get("id")
        .ok_or_else(|| Error::NotFound("no such kernel".into()))?;
    service::terminate_kernel(&app, &ctx, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn channels(
    State(app): State<Shared>,
    headers: HeaderMap,
    Path(params): Path<HashMap<String, String>>,
    Query(q): Query<HashMap<String, String>>,
    ws: std::result::Result<
        WebSocketUpgrade,
        axum::extract::ws::rejection::WebSocketUpgradeRejection,
    >,
) -> Result<Response> {
    let ws_id = params
        .get("ws")
        .ok_or_else(|| Error::NotFound("no such workspace".into()))?;
    let kernel_id = params
        .get("id")
        .ok_or_else(|| Error::NotFound("no such kernel".into()))?;

    let token = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .or_else(|| q.get("token").map(String::as_str))
        .ok_or_else(|| Error::NotFound("not found".into()))?;

    let identity = identity_of(&app, token)
        .await
        .map_err(|_| Error::NotFound("not found".into()))?;
    let ctx = WsCtx::open(&app, identity, ws_id).await?;
    service::authorize_channel(&app, &ctx, kernel_id).await?;

    let ws = ws.map_err(|e| Error::Invalid(format!("websocket upgrade required: {e}")))?;
    let app_clone = app.clone();
    let k_id = kernel_id.to_owned();
    Ok(ws.on_upgrade(move |socket| async move {
        service::handle_channel(app_clone, k_id, socket).await;
    }))
}

#[must_use]
pub fn routes() -> Routes {
    Routes::new()
        .post("/api/v1/workspaces/{ws}/kernels", start)
        .get("/api/v1/workspaces/{ws}/kernels", list)
        .delete("/api/v1/workspaces/{ws}/kernels/{id}", terminate)
        .get("/api/v1/workspaces/{ws}/kernels/{id}/channels", channels)
}
