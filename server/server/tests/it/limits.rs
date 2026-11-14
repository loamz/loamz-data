//! Abuse limits and organization suspension on `SQLite` and `Postgres`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::common;

use super::common::{ACME, Server, ana, fresh_db, server};
use axum::body::Body;
use loamz_data_server::compute::service as compute;
use serde_json::{Value, json};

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

fn problem(reply: &common::Reply) -> Value {
    assert_eq!(
        reply.content_type,
        "application/problem+json",
        "{}",
        reply.text()
    );
    reply.json()
}

async fn request_rate_limit_returns_retry_after(s: Server) {
    let mut limited = None;
    for _ in 0..40 {
        let reply = s.get("/api/v1/me", &ana()).await;
        if reply.status == 429 {
            limited = Some(reply);
            break;
        }
    }
    let reply = limited.expect("request bucket should reject after its burst");
    assert_eq!(problem(&reply)["status"], 429);
    assert!(
        reply
            .retry_after
            .as_deref()
            .and_then(|seconds| seconds.parse::<u64>().ok())
            .is_some_and(|seconds| seconds > 0),
        "429 must carry a positive Retry-After value"
    );
    let metric = s.bearer("GET", "/metrics", &"m".repeat(40), None).await;
    assert_eq!(metric.status, 200);
    assert!(
        String::from_utf8_lossy(&metric.bytes)
            .lines()
            .find(|line| line.starts_with("loamz_rate_limit_rejections_total "))
            .is_some_and(|line| line.ends_with(" 1")),
        "the rejection metric must count rate-limit responses"
    );
}
#[tokio::test]
async fn request_rate_limit_returns_retry_after_sqlite() {
    request_rate_limit_returns_retry_after(
        common::server_with_rate_limit(fresh_db(false).await, 1, 1).await,
    )
    .await;
}

#[tokio::test]
#[ignore = "needs LOAMZ_TEST_POSTGRES_URL"]
async fn request_rate_limit_returns_retry_after_postgres() {
    request_rate_limit_returns_retry_after(
        common::server_with_rate_limit(fresh_db(true).await, 1, 1).await,
    )
    .await;
}

async fn json_bodies_are_limited_separately_from_volume_uploads(s: Server) {
    let oversized = format!(
        "{{\"alias\":\"too-large\",\"admin_email\":\"ana@example.test\",\"admin_name\":\"{}\"}}",
        "x".repeat(1024 * 1024)
    );
    let reply = s
        .send(
            "POST",
            "/api/v1/orgs",
            Some(&common::token(&ana().with_role("platform-admin"))),
            Body::from(oversized),
        )
        .await;
    assert_eq!(reply.status, 413, "{}", reply.text());
    assert_eq!(problem(&reply)["status"], 413);
}
both!(json_bodies_are_limited_separately_from_volume_uploads);

async fn platform_admin_can_suspend_cancel_work_and_resume_an_org(s: Server) {
    let ws = s.acme().await;
    let target = s
        .post(
            &format!("/api/v1/workspaces/{ws}/compute/targets"),
            &ana(),
            json!({"name": "beta", "max_memory_mb": 512, "max_cpu_millis": 1000}),
        )
        .await;
    assert_eq!(target.status, 201, "{}", target.text());
    compute::authenticate_agent(&s.app, target.json()["secret"].as_str().unwrap())
        .await
        .unwrap();
    let queued = s
        .post(
            &format!("/api/v1/workspaces/{ws}/sql/statements"),
            &ana(),
            json!({"sql": "SELECT 1", "wait_s": 0}),
        )
        .await;
    assert_eq!(queued.status, 202, "{}", queued.text());
    let queued_id = queued.json()["id"].as_str().unwrap().to_owned();
    let another = s
        .post(
            &format!("/api/v1/workspaces/{ws}/sql/statements"),
            &ana(),
            json!({"sql": "SELECT 2", "wait_s": 0}),
        )
        .await;
    assert_eq!(another.status, 202, "{}", another.text());
    let running_id = another.json()["id"].as_str().unwrap().to_owned();
    sqlx::query("UPDATE runs SET state = 'running' WHERE id = $1")
        .bind(&running_id)
        .execute(s.app.db.pool())
        .await
        .unwrap();

    let privileged = ana().with_role("platform-admin");
    let hidden = s
        .put(
            &format!("/api/v1/platform/orgs/{ACME}/suspension"),
            &ana(),
            json!({"suspended": true}),
        )
        .await;
    assert_eq!(hidden.status, 404, "{}", hidden.text());
    let suspended = s
        .put(
            &format!("/api/v1/platform/orgs/{ACME}/suspension"),
            &privileged,
            json!({"suspended": true}),
        )
        .await;
    assert_eq!(suspended.status, 204, "{}", suspended.text());
    let state: String = sqlx::query_scalar("SELECT state FROM runs WHERE id = $1")
        .bind(queued_id)
        .fetch_one(s.app.db.pool())
        .await
        .unwrap();
    assert_eq!(state, "cancelled");
    let cancel_requested: i64 = sqlx::query_scalar("SELECT cancel FROM runs WHERE id = $1")
        .bind(running_id)
        .fetch_one(s.app.db.pool())
        .await
        .unwrap();
    assert_eq!(cancel_requested, 1);
    let audit_actions: Vec<String> =
        sqlx::query_scalar("SELECT action FROM audit WHERE org_id = $1 ORDER BY seq")
            .bind(ACME)
            .fetch_all(s.app.db.pool())
            .await
            .unwrap();
    assert!(audit_actions.iter().any(|a| a == "org.suspend"));

    let denied = s.get(&format!("/api/v1/workspaces/{ws}"), &ana()).await;
    assert_eq!(denied.status, 503, "{}", denied.text());
    assert_eq!(problem(&denied)["detail"], "this organization is suspended");

    let resumed = s
        .put(
            &format!("/api/v1/platform/orgs/{ACME}/suspension"),
            &privileged,
            json!({"suspended": false}),
        )
        .await;
    assert_eq!(resumed.status, 204, "{}", resumed.text());
    assert_eq!(
        s.get(&format!("/api/v1/workspaces/{ws}"), &ana())
            .await
            .status,
        200
    );
    let audit_actions: Vec<String> =
        sqlx::query_scalar("SELECT action FROM audit WHERE org_id = $1 ORDER BY seq")
            .bind(ACME)
            .fetch_all(s.app.db.pool())
            .await
            .unwrap();
    assert!(audit_actions.iter().any(|a| a == "org.resume"));
}
both!(platform_admin_can_suspend_cancel_work_and_resume_an_org);

async fn account_admin_caps_apply_across_all_workspaces(s: Server) {
    let ws = s.acme().await;
    let set = s
        .put(
            &format!("/api/v1/orgs/{ACME}/entitlements"),
            &ana(),
            json!({
                "max_active_runs": 1,
                "max_workspaces": 1,
                "max_storage_locations": 1,
                "max_service_principals": 1
            }),
        )
        .await;
    assert_eq!(set.status, 204, "{}", set.text());
    let limits = s
        .get(&format!("/api/v1/orgs/{ACME}/entitlements"), &ana())
        .await;
    assert_eq!(limits.status, 200, "{}", limits.text());
    assert_eq!(limits.json()["max_workspaces"], 1);

    let invalid = s
        .put(
            &format!("/api/v1/orgs/{ACME}/entitlements"),
            &ana(),
            json!({"max_workspaces": 0}),
        )
        .await;
    assert_eq!(invalid.status, 400, "{}", invalid.text());

    assert_workspace_and_principal_caps(&s, &ws).await;
    assert_storage_location_cap(&s, &ws).await;
    assert_active_run_cap(&s, &ws).await;
}

async fn assert_workspace_and_principal_caps(s: &Server, ws: &str) {
    let workspace = s
        .post(
            &format!("/api/v1/orgs/{ACME}/workspaces"),
            &ana(),
            json!({"name": "Second"}),
        )
        .await;
    assert_eq!(workspace.status, 409, "{}", workspace.text());

    let principals = format!("/api/v1/workspaces/{ws}/service-principals");
    assert_eq!(
        s.post(&principals, &ana(), json!({"name": "first"}))
            .await
            .status,
        201
    );
    let capped_principal = s.post(&principals, &ana(), json!({"name": "second"})).await;
    assert_eq!(capped_principal.status, 409, "{}", capped_principal.text());
}

async fn assert_storage_location_cap(s: &Server, ws: &str) {
    let storage = format!("/api/v1/workspaces/{ws}/storage");
    let credential = s
        .post(
            &format!("{storage}/credentials"),
            &ana(),
            json!({
                "name": "test",
                "provider": "rustfs",
                "endpoint": "http://127.0.0.1:9000",
                "secret": {
                    "kind": "sts",
                    "access_key_id": "fake-key",
                    "secret_access_key": "fake-secret"
                }
            }),
        )
        .await;
    assert_eq!(credential.status, 201, "{}", credential.text());
    let credential_id = credential.json()["id"].as_str().unwrap().to_owned();
    let location = |name| {
        json!({
            "name": name,
            "credential_id": credential_id,
            "bucket": "loamz-data",
            "prefix": name
        })
    };
    assert_eq!(
        s.post(&format!("{storage}/locations"), &ana(), location("one"),)
            .await
            .status,
        201
    );
    let capped_location = s
        .post(&format!("{storage}/locations"), &ana(), location("two"))
        .await;
    assert_eq!(capped_location.status, 409, "{}", capped_location.text());
}

async fn assert_active_run_cap(s: &Server, ws: &str) {
    let target = s
        .post(
            &format!("/api/v1/workspaces/{ws}/compute/targets"),
            &ana(),
            json!({"name": "beta", "max_memory_mb": 512, "max_cpu_millis": 1000}),
        )
        .await;
    assert_eq!(target.status, 201, "{}", target.text());
    compute::authenticate_agent(&s.app, target.json()["secret"].as_str().unwrap())
        .await
        .unwrap();
    let url = format!("/api/v1/workspaces/{ws}/sql/statements");
    assert_eq!(
        s.post(&url, &ana(), json!({"sql": "SELECT 1", "wait_s": 0}))
            .await
            .status,
        202
    );
    let capped_run = s
        .post(&url, &ana(), json!({"sql": "SELECT 2", "wait_s": 0}))
        .await;
    assert_eq!(capped_run.status, 429, "{}", capped_run.text());
}
both!(account_admin_caps_apply_across_all_workspaces);

async fn concurrent_resource_creation_respects_account_cap(s: Server) {
    let ws = s.acme().await;
    let set = s
        .put(
            &format!("/api/v1/orgs/{ACME}/entitlements"),
            &ana(),
            json!({"max_service_principals": 1}),
        )
        .await;
    assert_eq!(set.status, 204, "{}", set.text());
    let path = format!("/api/v1/workspaces/{ws}/service-principals");
    let first = ana();
    let second = ana();
    let (a, b) = tokio::join!(
        s.post(&path, &first, json!({"name": "first"})),
        s.post(&path, &second, json!({"name": "second"}))
    );
    let mut statuses = [a.status, b.status];
    statuses.sort_unstable();
    assert_eq!(statuses, [201, 409], "{} / {}", a.text(), b.text());
}
both!(concurrent_resource_creation_respects_account_cap);

async fn volume_uploads_use_their_larger_limit(s: Server) {
    let ws = s.acme().await;
    let catalog = s.make(&ws, &ana(), "catalog", "", "data").await;
    let schema = s.make(&ws, &ana(), "schema", &catalog, "raw").await;
    let volume = s.make(&ws, &ana(), "volume", &schema, "large").await;
    let bytes = vec![b'x'; 1024 * 1024 + 1];
    let reply = s.upload(&ws, &volume, "large.bin", &ana(), &bytes).await;
    assert_eq!(reply.status, 201, "{}", reply.text());
}

#[tokio::test]
async fn sqlite_volume_uploads_use_their_larger_limit() {
    let s = common::server_with(fresh_db(false).await, 2 * 1024 * 1024).await;
    volume_uploads_use_their_larger_limit(s).await;
}

#[tokio::test]
#[ignore = "needs LOAMZ_TEST_POSTGRES_URL"]
async fn postgres_volume_uploads_use_their_larger_limit() {
    let s = common::server_with(fresh_db(true).await, 2 * 1024 * 1024).await;
    volume_uploads_use_their_larger_limit(s).await;
}
