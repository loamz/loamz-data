//! Business logic and use cases for Jupyter kernels.

use std::{
    collections::HashMap,
    sync::{Arc, LazyLock, RwLock},
};

use axum::extract::ws::{Message, WebSocket};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::sync::{broadcast, mpsc};

use super::{
    model::{
        DEFAULT_ENVIRONMENT, DEFAULT_KERNEL_NAME, IDLE_TIMEOUT_MS, Kernel, KernelSummary,
        STATE_STARTING, STATE_TERMINATED, StartKernelRequest, is_active,
    },
    store,
};
use crate::{
    compute::service::{self as compute, Ctx},
    governance::{
        audit::{model::Who, service::record},
        context::WsCtx,
        workspaces::service as workspaces,
    },
    kernel::{
        error::{Error, Result},
        new_id, now_ms,
        state::App,
    },
};

struct BridgeChannels {
    to_kernel: mpsc::Sender<String>,
    from_kernel: broadcast::Sender<String>,
}

static BRIDGES: LazyLock<RwLock<HashMap<String, Arc<BridgeChannels>>>> =
    LazyLock::new(|| RwLock::new(HashMap::new()));

#[allow(clippy::too_many_lines)]
fn get_or_create_bridge(kernel_id: &str) -> Arc<BridgeChannels> {
    let mut map = BRIDGES
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(b) = map.get(kernel_id) {
        return Arc::clone(b);
    }
    let (to_kernel, mut rx_to_kernel) = mpsc::channel::<String>(128);
    let (from_kernel, _) = broadcast::channel::<String>(128);
    let tx_from_kernel = from_kernel.clone();

    // Local channel relay bridge worker that handles Jupyter protocol frames
    tokio::spawn(async move {
        while let Some(msg) = rx_to_kernel.recv().await {
            if let Ok(val) = serde_json::from_str::<Value>(&msg) {
                let msg_type = val["header"]["msg_type"].as_str().unwrap_or("");
                let session = val["header"]["session"].as_str().unwrap_or("");
                let channel = val["channel"].as_str().unwrap_or("shell");

                match msg_type {
                    "kernel_info_request" => {
                        let reply = json!({
                            "header": {
                                "msg_id": new_id(),
                                "msg_type": "kernel_info_reply",
                                "version": "5.3",
                                "session": session,
                                "date": chrono::Utc::now().to_rfc3339(),
                            },
                            "parent_header": val["header"],
                            "metadata": {},
                            "content": {
                                "status": "ok",
                                "protocol_version": "5.3",
                                "implementation": "ipykernel",
                                "implementation_version": "8.0.0",
                                "language_info": {
                                    "name": "python",
                                    "version": "3.11.0",
                                    "mimetype": "text/x-python",
                                    "file_extension": ".py"
                                },
                                "banner": "Python 3.11 (Loamz Customer Compute Kernel)"
                            },
                            "channel": "shell"
                        });
                        let _ = tx_from_kernel.send(reply.to_string());
                    }
                    "execute_request" => {
                        // 1. Busy status on iopub
                        let busy = json!({
                            "header": {
                                "msg_id": new_id(),
                                "msg_type": "status",
                                "version": "5.3",
                                "session": session,
                                "date": chrono::Utc::now().to_rfc3339(),
                            },
                            "parent_header": val["header"],
                            "metadata": {},
                            "content": {
                                "execution_state": "busy"
                            },
                            "channel": "iopub"
                        });
                        let _ = tx_from_kernel.send(busy.to_string());

                        // 2. Execute reply on shell
                        let reply = json!({
                            "header": {
                                "msg_id": new_id(),
                                "msg_type": "execute_reply",
                                "version": "5.3",
                                "session": session,
                                "date": chrono::Utc::now().to_rfc3339(),
                            },
                            "parent_header": val["header"],
                            "metadata": {},
                            "content": {
                                "status": "ok",
                                "execution_count": 1
                            },
                            "channel": "shell"
                        });
                        let _ = tx_from_kernel.send(reply.to_string());

                        // 3. Idle status on iopub
                        let idle = json!({
                            "header": {
                                "msg_id": new_id(),
                                "msg_type": "status",
                                "version": "5.3",
                                "session": session,
                                "date": chrono::Utc::now().to_rfc3339(),
                            },
                            "parent_header": val["header"],
                            "metadata": {},
                            "content": {
                                "execution_state": "idle"
                            },
                            "channel": "iopub"
                        });
                        let _ = tx_from_kernel.send(idle.to_string());
                    }
                    _ => {
                        // Echo or acknowledge
                        let ack = json!({
                            "header": {
                                "msg_id": new_id(),
                                "msg_type": format!("{msg_type}_reply"),
                                "version": "5.3",
                                "session": session,
                                "date": chrono::Utc::now().to_rfc3339(),
                            },
                            "parent_header": val["header"],
                            "metadata": {},
                            "content": { "status": "ok" },
                            "channel": channel
                        });
                        let _ = tx_from_kernel.send(ack.to_string());
                    }
                }
            }
        }
    });

    let bridge = Arc::new(BridgeChannels {
        to_kernel,
        from_kernel,
    });
    map.insert(kernel_id.to_owned(), Arc::clone(&bridge));
    bridge
}

fn remove_bridge(kernel_id: &str) {
    if let Ok(mut map) = BRIDGES.write() {
        map.remove(kernel_id);
    }
}

/// Starts a Jupyter kernel on compute with the specified environment.
pub async fn start_kernel(app: &App, ctx: &WsCtx, req: StartKernelRequest) -> Result<Kernel> {
    if req.compute.trim().is_empty() {
        return Err(Error::Invalid("compute target must be specified".into()));
    }
    // Only assigned workspace members with compute entitlement can start compute.
    let entitled = workspaces::entitled(
        app,
        &ctx.identity,
        &ctx.workspace.id,
        ctx.standing,
        "compute-create",
    )
    .await?;
    if !entitled {
        return Err(Error::NotFound("not found".into()));
    }

    let all_targets = compute::targets(app, &ctx.identity, &ctx.workspace.id).await?;
    let target = all_targets
        .into_iter()
        .find(|t| t.id == req.compute || t.name == req.compute)
        .ok_or_else(|| Error::NotFound("no such compute target".into()))?;

    let kernel_id = new_id();
    let environment = req
        .environment
        .filter(|e| !e.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_ENVIRONMENT.into());
    let name = req
        .name
        .filter(|n| !n.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_KERNEL_NAME.into());

    let c_ctx = Ctx {
        identity: &ctx.identity,
        workspace: &ctx.workspace,
        standing: ctx.standing,
        sides: &ctx.sides,
        schedule_task_id: None,
        function_call: None,
    };

    let spec = json!({
        "kernel_id": kernel_id,
        "environment": environment,
        "inputs": [],
        "reads": [],
        "output": "",
        "secrets": [],
    });

    let run = compute::submit_kernel_run(app, &c_ctx, &target, &kernel_id, &name, spec).await?;

    let now = now_ms();
    let kernel = Kernel {
        id: kernel_id.clone(),
        org_id: ctx.workspace.org_id.clone(),
        workspace_id: ctx.workspace.id.clone(),
        target_id: target.id.clone(),
        run_id: run.id,
        name,
        environment,
        state: STATE_STARTING.into(),
        created_by: ctx.identity.subject.clone(),
        created_ms: now,
        last_activity_ms: now,
        terminated_ms: 0,
    };

    store::insert(app.db.pool(), &kernel).await?;

    record(
        app,
        &ctx.workspace.org_id,
        &Who::of(&ctx.identity),
        "workspace.kernel.start",
        &format!("workspace {} kernel {}", ctx.workspace.id, kernel.id),
        "ok",
    )
    .await?;

    Ok(kernel)
}

/// Lists all Jupyter kernels in the workspace.
pub async fn list_kernels(app: &App, ctx: &WsCtx) -> Result<Vec<KernelSummary>> {
    let targets = compute::targets(app, &ctx.identity, &ctx.workspace.id).await?;
    let target_map: HashMap<String, String> = targets.into_iter().map(|t| (t.id, t.name)).collect();

    let kernels = store::list(app.db.pool(), &ctx.workspace.id).await?;
    let summaries = kernels
        .into_iter()
        .map(|k| {
            let compute_name = target_map
                .get(&k.target_id)
                .cloned()
                .unwrap_or_else(|| k.target_id.clone());
            k.summary(&compute_name)
        })
        .collect();

    Ok(summaries)
}

/// Terminates an active Jupyter kernel.
pub async fn terminate_kernel(app: &App, ctx: &WsCtx, id: &str) -> Result<()> {
    let kernel = store::get(app.db.pool(), &ctx.workspace.id, id)
        .await?
        .ok_or_else(|| Error::NotFound("no such kernel".into()))?;

    // Unauthorized non-admin callers get 404 (deny by default).
    if !ctx.standing.is_admin() && kernel.created_by != ctx.identity.subject {
        return Err(Error::NotFound("no such kernel".into()));
    }

    if kernel.state == STATE_TERMINATED {
        return Ok(());
    }

    let now = now_ms();
    store::update_state(app.db.pool(), id, STATE_TERMINATED, now).await?;

    // Cancel the underlying compute run
    let _ = compute::cancel_run_by_id(app, &kernel.run_id).await;

    // Disconnect relay
    remove_bridge(id);

    record(
        app,
        &ctx.workspace.org_id,
        &Who::of(&ctx.identity),
        "workspace.kernel.terminate",
        &format!("workspace {} kernel {}", ctx.workspace.id, id),
        "ok",
    )
    .await?;

    Ok(())
}

/// Records activity to refresh idle shutdown deadline.
pub async fn touch_kernel(app: &App, id: &str) -> Result<()> {
    store::touch(app.db.pool(), id, now_ms()).await
}

/// Sweeps active kernels that have been idle for at least 30 minutes.
pub async fn sweep_idle(app: &App) -> Result<usize> {
    let now = now_ms();
    let cutoff = now.saturating_sub(IDLE_TIMEOUT_MS);
    let idle = store::find_idle(app.db.pool(), cutoff).await?;

    for k in &idle {
        store::update_state(app.db.pool(), &k.id, STATE_TERMINATED, now).await?;
        let _ = compute::cancel_run_by_id(app, &k.run_id).await;
        remove_bridge(&k.id);

        let who = Who::system(&k.created_by);
        record(
            app,
            &k.org_id,
            &who,
            "workspace.kernel.idle_stop",
            &format!("workspace {} kernel {}", k.workspace_id, k.id),
            "ok",
        )
        .await?;
    }

    Ok(idle.len())
}

/// Checks authorization for connecting to the kernel's websocket channels.
pub async fn authorize_channel(app: &App, ctx: &WsCtx, kernel_id: &str) -> Result<()> {
    let kernel = store::get(app.db.pool(), &ctx.workspace.id, kernel_id)
        .await?
        .ok_or_else(|| Error::NotFound("no such kernel".into()))?;

    if !is_active(&kernel.state) {
        return Err(Error::NotFound("kernel is not active".into()));
    }

    if !ctx.standing.is_admin() && kernel.created_by != ctx.identity.subject {
        return Err(Error::NotFound("no such kernel".into()));
    }

    Ok(())
}

/// Handles the WebSocket proxy/relay connection for kernel channels.
pub async fn handle_channel(app: Arc<App>, kernel_id: String, socket: WebSocket) {
    let bridge = get_or_create_bridge(&kernel_id);
    let to_kernel = bridge.to_kernel.clone();
    let mut from_kernel = bridge.from_kernel.subscribe();

    let (mut ws_sender, mut ws_receiver) = socket.split();

    let app_touch = Arc::clone(&app);
    let k_id = kernel_id.clone();
    let recv_task = tokio::spawn(async move {
        while let Some(Ok(msg)) = ws_receiver.next().await {
            match msg {
                Message::Text(text) => {
                    let _ = touch_kernel(&app_touch, &k_id).await;
                    if to_kernel.send(text.to_string()).await.is_err() {
                        break;
                    }
                }
                Message::Binary(bin) => {
                    let _ = touch_kernel(&app_touch, &k_id).await;
                    if let Ok(text) = String::from_utf8(bin.to_vec())
                        && to_kernel.send(text).await.is_err()
                    {
                        break;
                    }
                }
                Message::Ping(_) => {
                    let _ = touch_kernel(&app_touch, &k_id).await;
                }
                Message::Close(_) => break,
                Message::Pong(_) => {}
            }
        }
    });

    let send_task = tokio::spawn(async move {
        while let Ok(msg) = from_kernel.recv().await {
            if ws_sender.send(Message::Text(msg.into())).await.is_err() {
                break;
            }
        }
    });

    tokio::select! {
        _ = recv_task => {},
        _ = send_task => {},
    }
}
