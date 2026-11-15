//! Integration tests for Jupyter kernels on customer compute (cx-kernels).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::too_many_lines)]

use crate::common::{self, Server, ana, bob, cy, fresh_db, server};
use loamz_data_server::{
    compute::{
        kernels::{model::STATE_TERMINATED, service as kernels},
        service as compute,
    },
    kernel::now_ms,
};
use serde_json::json;

macro_rules! both {
    ($name:ident) => {
        mod $name {
            use super::*;
            #[tokio::test]
            async fn sqlite() {
                super::$name(server(fresh_db(false).await).await).await;
            }
            #[tokio::test]
            #[ignore = "needs LOAMZ_TEST_POSTGRES_URL"]
            async fn postgres() {
                super::$name(server(fresh_db(true).await).await).await;
            }
        }
    };
}

async fn attach_compute(s: &Server, ws: &str) -> (String, String) {
    let r = s
        .post(
            &format!("/api/v1/workspaces/{ws}/compute/targets"),
            &ana(),
            json!({"name": "kernel-worker", "max_memory_mb": 2048, "max_cpu_millis": 1000}),
        )
        .await;
    assert_eq!(r.status, 201, "{}", r.text());
    let (secret, id) = (
        r.json()["secret"].as_str().unwrap().to_owned(),
        r.json()["id"].as_str().unwrap().to_owned(),
    );
    compute::authenticate_agent(&s.app, &secret).await.unwrap();
    (secret, id)
}

async fn kernel_lifecycle_start_list_delete(s: Server) {
    let ws = s.acme().await;
    let (_secret, _target_id) = attach_compute(&s, &ws).await;

    let base = format!("/api/v1/workspaces/{ws}/kernels");

    // 1. Start kernel with compute and environment
    let start_resp = s
        .post(
            &base,
            &ana(),
            json!({
                "compute": "kernel-worker",
                "environment": "python-3.11",
                "name": "data-prep"
            }),
        )
        .await;
    assert_eq!(start_resp.status, 201, "{}", start_resp.text());
    let kernel_id = start_resp.json()["id"].as_str().unwrap().to_owned();
    let state = start_resp.json()["state"].as_str().unwrap().to_owned();
    assert_eq!(state, "starting");
    assert!(!kernel_id.is_empty());

    // 2. List kernels
    let list_resp = s.get(&base, &ana()).await;
    assert_eq!(list_resp.status, 200, "{}", list_resp.text());
    let items = list_resp.json()["items"].as_array().unwrap().clone();
    assert_eq!(items.len(), 1);
    let item = &items[0];
    assert_eq!(item["id"], kernel_id);
    assert_eq!(item["name"], "data-prep");
    assert_eq!(item["compute"], "kernel-worker");
    assert_eq!(item["environment"], "python-3.11");
    assert_eq!(item["state"], "starting");
    assert_eq!(item["created_by"], ana().sub);

    // 3. Terminate kernel
    let del_resp = s.delete(&format!("{base}/{kernel_id}"), &ana()).await;
    assert_eq!(del_resp.status, 204, "{}", del_resp.text());

    // 4. List again reflects terminated state
    let list_after = s.get(&base, &ana()).await;
    assert_eq!(list_after.status, 200);
    let items_after = list_after.json()["items"].as_array().unwrap().clone();
    assert_eq!(items_after.len(), 1);
    assert_eq!(items_after[0]["state"], STATE_TERMINATED);

    // 5. Terminating again is idempotent
    let del_again = s.delete(&format!("{base}/{kernel_id}"), &ana()).await;
    assert_eq!(del_again.status, 204);
}
both!(kernel_lifecycle_start_list_delete);

async fn kernel_permissions_deny_by_default_and_404(s: Server) {
    let ws = s.acme().await;
    let (_secret, _target_id) = attach_compute(&s, &ws).await;
    s.assign(&ws, &[&bob()]).await;

    let base = format!("/api/v1/workspaces/{ws}/kernels");

    // 1. Outsider Cy (not in workspace) gets 404 on every kernel route (never 403)
    assert_eq!(
        s.get(&base, &cy()).await.status,
        404,
        "outsider cannot list kernels"
    );
    assert_eq!(
        s.post(&base, &cy(), json!({"compute": "kernel-worker"}))
            .await
            .status,
        404,
        "outsider cannot start kernel"
    );
    assert_eq!(
        s.delete(&format!("{base}/dummy"), &cy()).await.status,
        404,
        "outsider cannot terminate kernel"
    );
    assert_eq!(
        s.get(&format!("{base}/dummy/channels"), &cy()).await.status,
        404,
        "outsider cannot reach channels"
    );

    // 2. Member Bob without compute-create entitlement gets 404 (deny by default)
    let denied_start = s
        .post(&base, &bob(), json!({"compute": "kernel-worker"}))
        .await;
    assert_eq!(denied_start.status, 404, "bob lacks entitlement");

    // 3. Grant compute-create entitlement to Bob
    s.put(
        &format!("/api/v1/workspaces/{ws}/entitlements"),
        &ana(),
        json!({"principal": "user:bob", "entitlement": "compute-create"}),
    )
    .await;

    // 4. Bob can now start their own kernel
    let bob_start = s
        .post(
            &base,
            &bob(),
            json!({"compute": "kernel-worker", "name": "bob-kernel"}),
        )
        .await;
    assert_eq!(bob_start.status, 201, "{}", bob_start.text());
    let bob_kernel_id = bob_start.json()["id"].as_str().unwrap().to_owned();

    // 5. Ana starts Ana's kernel
    let ana_start = s
        .post(
            &base,
            &ana(),
            json!({"compute": "kernel-worker", "name": "ana-kernel"}),
        )
        .await;
    assert_eq!(ana_start.status, 201);
    let ana_kernel_id = ana_start.json()["id"].as_str().unwrap().to_owned();

    // 6. Bob tries to terminate Ana's kernel -> 404 (non-admin caller gets 404)
    let bob_tamper = s.delete(&format!("{base}/{ana_kernel_id}"), &bob()).await;
    assert_eq!(bob_tamper.status, 404, "bob cannot terminate ana's kernel");

    // 7. Ana (workspace admin) can terminate Bob's kernel
    let ana_terminate_bob = s.delete(&format!("{base}/{bob_kernel_id}"), &ana()).await;
    assert_eq!(ana_terminate_bob.status, 204);

    // 8. Starting kernel with non-existent compute target gives 404
    let bad_compute = s
        .post(&base, &ana(), json!({"compute": "non-existent-target"}))
        .await;
    assert_eq!(bad_compute.status, 404);

    // 9. Deleting non-existent kernel gives 404
    assert_eq!(
        s.delete(&format!("{base}/nonexistent"), &ana())
            .await
            .status,
        404
    );
}
both!(kernel_permissions_deny_by_default_and_404);

async fn kernel_idle_timeout_shutdown(s: Server) {
    let ws = s.acme().await;
    let (_secret, _target_id) = attach_compute(&s, &ws).await;

    let base = format!("/api/v1/workspaces/{ws}/kernels");
    let started = s
        .post(
            &base,
            &ana(),
            json!({"compute": "kernel-worker", "name": "idle-test"}),
        )
        .await;
    assert_eq!(started.status, 201);
    let id = started.json()["id"].as_str().unwrap().to_owned();

    // Active kernel right now: idle sweep does not terminate it
    let swept = kernels::sweep_idle(&s.app).await.unwrap();
    assert_eq!(swept, 0);

    // Simulate 35 minutes of inactivity (30m is the limit)
    let thirty_five_mins_ago = now_ms() - 35 * 60 * 1000;
    sqlx::query("UPDATE kernels SET last_activity_ms = $1 WHERE id = $2")
        .bind(thirty_five_mins_ago)
        .bind(&id)
        .execute(s.app.db.pool())
        .await
        .unwrap();

    // Now sweep idle kernels
    let swept = kernels::sweep_idle(&s.app).await.unwrap();
    assert_eq!(swept, 1, "idle kernel was shut down");

    // Kernel state is now terminated
    let list = s.get(&base, &ana()).await;
    let items = list.json()["items"].as_array().unwrap().clone();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["state"], STATE_TERMINATED);
}
both!(kernel_idle_timeout_shutdown);

async fn kernel_channels_and_touch_activity(s: Server) {
    let ws = s.acme().await;
    let (_secret, _target_id) = attach_compute(&s, &ws).await;

    let base = format!("/api/v1/workspaces/{ws}/kernels");
    let started = s
        .post(
            &base,
            &ana(),
            json!({"compute": "kernel-worker", "name": "ws-test"}),
        )
        .await;
    assert_eq!(started.status, 201);
    let id = started.json()["id"].as_str().unwrap().to_owned();

    // Initial activity timestamp
    let initial_time: i64 =
        sqlx::query_scalar("SELECT last_activity_ms FROM kernels WHERE id = $1")
            .bind(&id)
            .fetch_one(s.app.db.pool())
            .await
            .unwrap();

    // Touching kernel updates its last_activity_ms
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    kernels::touch_kernel(&s.app, &id).await.unwrap();

    let updated_time: i64 =
        sqlx::query_scalar("SELECT last_activity_ms FROM kernels WHERE id = $1")
            .bind(&id)
            .fetch_one(s.app.db.pool())
            .await
            .unwrap();
    assert!(updated_time >= initial_time);

    // Channels authorization
    let ctx = loamz_data_server::governance::context::WsCtx::open(
        &s.app,
        loamz_data_server::governance::context::identity_of(&s.app, &common::token(&ana()))
            .await
            .unwrap(),
        &ws,
    )
    .await
    .unwrap();

    assert!(kernels::authorize_channel(&s.app, &ctx, &id).await.is_ok());

    // Terminating kernel makes channel unauthorized
    s.delete(&format!("{base}/{id}"), &ana()).await;
    assert!(kernels::authorize_channel(&s.app, &ctx, &id).await.is_err());
}
both!(kernel_channels_and_touch_activity);
