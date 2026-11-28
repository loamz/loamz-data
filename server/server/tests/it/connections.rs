#![allow(clippy::unwrap_used, clippy::expect_used, clippy::too_many_lines)]

use axum::body::Body;
use loamz_data_server::compute::service as compute;
use serde_json::{Value, json};

use crate::common::{self, ACME, Server, ana, bob, cy, fresh_db, server};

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

async fn agent(
    s: &Server,
    method: &str,
    path: &str,
    secret: &str,
    body: Option<Value>,
) -> common::Reply {
    s.send(
        method,
        path,
        Some(secret),
        body.map_or_else(Body::empty, |b| Body::from(b.to_string())),
    )
    .await
}

async fn connection_crud_vault_and_404_for_non_admins(s: Server) {
    let ws = s.acme().await;
    let r = s
        .put(
            &format!("/api/v1/workspaces/{ws}/members"),
            &ana(),
            json!({"principal": "user:bob", "role": "user"}),
        )
        .await;
    assert_eq!(r.status, 204, "{}", r.text());

    // 1. Non-admin member gets 403 on create; non-member (cy) gets 404.
    let r = s
        .post(
            &format!("/api/v1/workspaces/{ws}/connections"),
            &bob(),
            json!({
                "name": "pg_prod",
                "kind": "postgres",
                "host": "db.example.com",
                "port": 5432,
                "database": "app",
                "username": "reader",
                "password": "super-secret-password"
            }),
        )
        .await;
    assert_eq!(r.status, 403, "{}", r.text());

    let r_outsider = s
        .get(&format!("/api/v1/workspaces/{ws}/connections"), &cy())
        .await;
    assert_eq!(r_outsider.status, 404, "{}", r_outsider.text());

    // 2. Admin creates a Postgres connection; password is stored in OpenBao and never returned.
    let r = s
        .post(
            &format!("/api/v1/workspaces/{ws}/connections"),
            &ana(),
            json!({
                "name": "pg_prod",
                "kind": "postgres",
                "host": "db.example.com",
                "port": 5432,
                "database": "app",
                "username": "reader",
                "password": "super-secret-password",
                "allowed_hosts": []
            }),
        )
        .await;
    assert_eq!(r.status, 201, "{}", r.text());
    let created = r.json();
    assert_eq!(created["name"], "pg_prod");
    assert_eq!(created["kind"], "postgres");
    assert_eq!(
        created["secret"],
        format!("connections/{ws}/pg_prod#password")
    );
    assert!(!r.text().contains("super-secret-password"));

    // 3. Invalid kind or missing password rejected.
    let r = s
        .post(
            &format!("/api/v1/workspaces/{ws}/connections"),
            &ana(),
            json!({
                "name": "bad_kind",
                "kind": "oracle",
                "host": "db.example.com",
                "password": "pw"
            }),
        )
        .await;
    assert_eq!(r.status, 400, "{}", r.text());

    // 4. Admin lists full records; non-admin member lists only name and kind.
    let admin_list = s
        .get(&format!("/api/v1/workspaces/{ws}/connections"), &ana())
        .await;
    assert_eq!(admin_list.status, 200);
    assert_eq!(admin_list.json()["items"][0]["host"], "db.example.com");

    let member_list = s
        .get(&format!("/api/v1/workspaces/{ws}/connections"), &bob())
        .await;
    assert_eq!(member_list.status, 200);
    assert_eq!(
        member_list.json()["items"],
        json!([{ "name": "pg_prod", "kind": "postgres" }])
    );

    // 5. Non-admin member gets 403 on get/test; non-member gets 404.
    assert_eq!(
        s.get(
            &format!("/api/v1/workspaces/{ws}/connections/pg_prod"),
            &bob()
        )
        .await
        .status,
        403
    );
    assert_eq!(
        s.get(
            &format!("/api/v1/workspaces/{ws}/connections/pg_prod"),
            &cy()
        )
        .await
        .status,
        404
    );
    assert_eq!(
        s.post(
            &format!("/api/v1/workspaces/{ws}/connections/pg_prod/test"),
            &bob(),
            json!({}),
        )
        .await
        .status,
        403
    );

    // 6. Admin rotates password via PUT; secret_version increments in vault, never returned.
    let r = s
        .put(
            &format!("/api/v1/workspaces/{ws}/connections/pg_prod"),
            &ana(),
            json!({
                "kind": "postgres",
                "host": "db2.example.com",
                "port": 5433,
                "database": "app",
                "username": "reader",
                "password": "rotated-secret-password"
            }),
        )
        .await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(r.json()["host"], "db2.example.com");
    assert!(!r.text().contains("rotated-secret-password"));

    // 7. Admin attaches compute and tests connection; runner lease receives egress grant with rotated password,
    //    while run_view never exposes the password.
    let target = s
        .post(
            &format!("/api/v1/workspaces/{ws}/compute/targets"),
            &ana(),
            json!({ "name": "test-runner", "max_memory_mb": 2048, "max_cpu_millis": 1000 }),
        )
        .await;
    assert_eq!(target.status, 201, "{}", target.text());
    let target_secret = target.json()["secret"].as_str().unwrap().to_owned();
    compute::authenticate_agent(&s.app, &target_secret)
        .await
        .unwrap();
    // An agent is online once it polls lease.
    let _ = agent(
        &s,
        "POST",
        "/api/v1/agent/lease?wait_s=0",
        &target_secret,
        None,
    )
    .await;

    let server_clone = s.clone();
    let ws_clone = ws.clone();
    let test_req = tokio::spawn(async move {
        server_clone
            .post(
                &format!("/api/v1/workspaces/{ws_clone}/connections/pg_prod/test?wait_s=10"),
                &ana(),
                json!({}),
            )
            .await
    });

    // Runner polls lease and verifies egress grant carries the rotated password, then completes with version.
    let lease_reply = agent(
        &s,
        "POST",
        "/api/v1/agent/lease?wait_s=5",
        &target_secret,
        None,
    )
    .await;
    if lease_reply.status != 200 {
        let early = test_req.await.unwrap();
        panic!(
            "lease status {}: {}; test_req status {}: {}",
            lease_reply.status,
            lease_reply.text(),
            early.status,
            early.text()
        );
    }
    let lease = lease_reply.json();
    assert_eq!(lease["egress"][0]["name"], "pg_prod");
    assert_eq!(lease["egress"][0]["host"], "db2.example.com");
    assert_eq!(lease["egress"][0]["port"], 5433);
    assert_eq!(lease["egress"][0]["password"], "rotated-secret-password");
    let run_id = lease["run"]["id"].as_str().unwrap().to_owned();

    let comp = agent(
        &s,
        "POST",
        &format!("/api/v1/agent/runs/{run_id}/complete"),
        &target_secret,
        Some(json!({
            "state": "succeeded",
            "exit_code": 0,
            "stdout": serde_json::to_string(&json!({
                "ok": true,
                "version": "PostgreSQL 17.0",
                "message": "Connected to pg_prod",
                "latency_ms": 12,
                "tables": ["public.orders"]
            })).unwrap(),
            "stderr": "",
            "result": "",
            "error": ""
        })),
    )
    .await;
    assert_eq!(comp.status, 204, "{}", comp.text());

    let test_res = test_req.await.unwrap();
    assert_eq!(test_res.status, 200, "{}", test_res.text());
    assert_eq!(test_res.json()["ok"], true);
    assert_eq!(test_res.json()["version"], "PostgreSQL 17.0");
    assert_eq!(test_res.json()["tables"], json!(["public.orders"]));

    // 8. Audit trail recorded connection lifecycle.
    let audit = s
        .get(&format!("/api/v1/orgs/{ACME}/audit?limit=200"), &ana())
        .await;
    assert_eq!(audit.status, 200);
    let actions: Vec<String> = audit.json()["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|e| e["action"].as_str().map(str::to_owned))
        .collect();
    assert!(actions.iter().any(|a| a == "workspace.connection.create"));
    assert!(actions.iter().any(|a| a == "workspace.connection.update"));

    // 9. Delete connection.
    let del = s
        .delete(
            &format!("/api/v1/workspaces/{ws}/connections/pg_prod"),
            &ana(),
        )
        .await;
    assert_eq!(del.status, 204, "{}", del.text());
}

both!(connection_crud_vault_and_404_for_non_admins);

async fn ingest_submits_narrowed_write_job_and_records_lineage(s: Server) {
    let ws = s.acme().await;
    let cat = s.make(&ws, &ana(), "catalog", "", "analytics").await;
    let sch = s.make(&ws, &ana(), "schema", &cat, "raw").await;

    // Create connection
    let r = s
        .post(
            &format!("/api/v1/workspaces/{ws}/connections"),
            &ana(),
            json!({
                "name": "src_pg",
                "kind": "postgres",
                "host": "db.example.com",
                "port": 5432,
                "database": "app",
                "username": "reader",
                "password": "secret-password"
            }),
        )
        .await;
    assert_eq!(r.status, 201, "{}", r.text());

    // Attach compute
    let target = s
        .post(
            &format!("/api/v1/workspaces/{ws}/compute/targets"),
            &ana(),
            json!({ "name": "ingest-runner", "max_memory_mb": 2048, "max_cpu_millis": 1000 }),
        )
        .await;
    let target_secret = target.json()["secret"].as_str().unwrap().to_owned();
    compute::authenticate_agent(&s.app, &target_secret)
        .await
        .unwrap();
    let _ = agent(
        &s,
        "POST",
        "/api/v1/agent/lease?wait_s=0",
        &target_secret,
        None,
    )
    .await;

    // Submit ingest
    let ing = s
        .post(
            &format!("/api/v1/workspaces/{ws}/ingest"),
            &ana(),
            json!({
                "connection": "src_pg",
                "source": { "tables": ["public.orders"] },
                "target": "analytics.raw.orders",
                "mode": "create"
            }),
        )
        .await;
    assert_eq!(ing.status, 202, "{}", ing.text());
    let run_id = ing.json()["id"].as_str().unwrap().to_owned();

    // Runner leases it and gets egress + table_writes
    let lease_reply = agent(
        &s,
        "POST",
        "/api/v1/agent/lease?wait_s=2",
        &target_secret,
        None,
    )
    .await;
    assert_eq!(lease_reply.status, 200, "{}", lease_reply.text());
    let lease = lease_reply.json();
    assert_eq!(lease["egress"][0]["name"], "src_pg");
    assert_eq!(
        lease["run"]["spec"]["table_writes"][0]["name"],
        "analytics.raw.orders"
    );

    // Simulate table created in catalog and job succeeded
    let tbl = s.make(&ws, &ana(), "table", &sch, "orders").await;
    let comp = agent(
        &s,
        "POST",
        &format!("/api/v1/agent/runs/{run_id}/complete"),
        &target_secret,
        Some(json!({
            "state": "succeeded",
            "exit_code": 0,
            "stdout": "{\"rows\": 5}",
            "stderr": "",
            "result": "",
            "error": ""
        })),
    )
    .await;
    assert_eq!(comp.status, 204, "{}", comp.text());

    // Lineage shows connection src_pg -> table analytics.raw.orders
    let lin = s
        .get(
            &format!("/api/v1/workspaces/{ws}/securables/{tbl}/lineage?direction=up"),
            &ana(),
        )
        .await;
    assert_eq!(lin.status, 200, "{}", lin.text());
    let lin_json = lin.json();
    assert!(
        lin_json["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|n| n["kind"] == "connection" && n["name"] == "src_pg"),
        "{lin_json}"
    );
}

both!(ingest_submits_narrowed_write_job_and_records_lineage);
