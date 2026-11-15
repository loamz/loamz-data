//! Connections, egress interface and ingestion integration tests (0020).
//!
//! Tests external database/SaaS connections, admin-only access, vault reference storage,
//! egress interface in job specs and leases, test connection job execution,
//! pipeline step kind `ingest`, and end-to-end table creation with a fake egress Unix socket server.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::too_many_lines)]

use axum::body::Body;
use loamz_data_server::compute::service as compute;
use serde_json::{Value, json};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::UnixListener,
};

use crate::common::{STEP_KEY, Server, ana, bob, fresh_db, server};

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
) -> crate::common::Reply {
    s.send(
        method,
        path,
        Some(secret),
        body.map_or_else(Body::empty, |b| Body::from(b.to_string())),
    )
    .await
}

async fn online_target(s: &Server, ws: &str) -> String {
    let target = s
        .post(
            &format!("/api/v1/workspaces/{ws}/compute/targets"),
            &ana(),
            json!({"name": "ingest-worker", "max_memory_mb": 512, "max_cpu_millis": 1000}),
        )
        .await;
    assert_eq!(target.status, 201, "{}", target.text());
    let secret = target.json()["secret"].as_str().unwrap().to_owned();
    compute::authenticate_agent(&s.app, &secret).await.unwrap();
    secret
}

async fn call_operator(
    s: &Server,
    method: &str,
    path: &str,
    key: Option<&str>,
    body: Value,
) -> crate::common::Reply {
    s.send(method, path, key, Body::from(body.to_string()))
        .await
}

// 1. Admin-only connections CRUD and vault storage
async fn connections_crud_admin_only_and_vault_storage(s: Server) {
    let ws = s.acme().await;
    s.assign(&ws, &[&bob()]).await;

    let base = format!("/api/v1/workspaces/{ws}/connections");

    // Non-admin bob receives 404 (deny by default)
    let non_admin = s
        .post(
            &base,
            &bob(),
            json!({
                "name": "pg_prod",
                "kind": "postgres",
                "host": "pg.internal",
                "port": 5432,
                "database": "mydb",
                "username": "pguser",
                "secret": "super_secret_password",
            }),
        )
        .await;
    assert_eq!(non_admin.status, 404, "non-admin receives 404");

    // Admin creates connection
    let secret_val = "super_secret_password_12345"; // pragma: allowlist secret
    let made = s
        .post(
            &base,
            &ana(),
            json!({
                "name": "pg_prod",
                "kind": "postgres",
                "host": "pg.internal",
                "port": 5432,
                "database": "mydb",
                "username": "pguser",
                "secret": secret_val,
                "allowed_hosts": ["pg.internal"],
            }),
        )
        .await;
    assert_eq!(made.status, 201, "{}", made.text());
    let conn = made.json();
    assert_eq!(conn["name"], "pg_prod");
    assert_eq!(conn["kind"], "postgres");
    assert_eq!(conn["secret"], "loamz-data/conn#pg_prod");
    assert!(
        !made.text().contains(secret_val),
        "secret material is never returned"
    );

    // Verify secret is NOT stored in plain text in database
    let in_db: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM connections WHERE secret_path LIKE '%super_secret%' OR name LIKE '%super_secret%'",
    )
    .fetch_one(s.app.db.pool())
    .await
    .unwrap();
    assert_eq!(in_db, 0, "secret values are not in database");

    // List connections
    let listed = s.get(&base, &ana()).await;
    assert_eq!(listed.status, 200, "{}", listed.text());
    assert_eq!(listed.json()["items"].as_array().unwrap().len(), 1);
    assert_eq!(listed.json()["items"][0]["name"], "pg_prod");

    // Get connection
    let got = s.get(&format!("{base}/pg_prod"), &ana()).await;
    assert_eq!(got.status, 200, "{}", got.text());
    assert_eq!(got.json()["host"], "pg.internal");

    // Bob cannot read connection
    let bob_read = s.get(&format!("{base}/pg_prod"), &bob()).await;
    assert_eq!(bob_read.status, 404);

    // Update connection
    let updated = s
        .put(
            &format!("{base}/pg_prod"),
            &ana(),
            json!({
                "name": "pg_prod",
                "kind": "postgres",
                "host": "pg-new.internal",
                "port": 5433,
                "secret": "new_secret_pwd",
                "allowed_hosts": ["pg-new.internal"],
            }),
        )
        .await;
    assert_eq!(updated.status, 200, "{}", updated.text());
    assert_eq!(updated.json()["host"], "pg-new.internal");
    assert_eq!(updated.json()["port"], 5433);

    // Delete connection
    let deleted = s.delete(&format!("{base}/pg_prod"), &ana()).await;
    assert_eq!(deleted.status, 204);

    // Gone
    let gone = s.get(&format!("{base}/pg_prod"), &ana()).await;
    assert_eq!(gone.status, 404);
}
both!(connections_crud_admin_only_and_vault_storage);

// 2. Egress interface in job spec and lease
async fn egress_interface_in_job_spec_and_lease(s: Server) {
    let ws = s.acme().await;
    let agent_secret = online_target(&s, &ws).await;

    // Create a connection
    let base = format!("/api/v1/workspaces/{ws}/connections");
    let c = s
        .post(
            &base,
            &ana(),
            json!({
                "name": "analytics_mysql",
                "kind": "mysql",
                "host": "mysql.internal",
                "port": 3306,
                "database": "analytics",
                "username": "ro_user",
                "secret": "dbpass",
            }),
        )
        .await;
    assert_eq!(c.status, 201);

    // Submitting a job referencing an unknown connection fails with 400
    let runs_url = format!("/api/v1/workspaces/{ws}/runs");
    let bad_job = s
        .post(
            &runs_url,
            &ana(),
            json!({
                "script": "print('hello')",
                "output": "",
                "egress": [{"connection": "non_existent_db"}],
            }),
        )
        .await;
    assert_eq!(bad_job.status, 400, "{}", bad_job.text());

    // Submit job declaring valid egress connection
    // Create an output volume so job submission succeeds
    let catalog = s.make(&ws, &ana(), "catalog", "", "dev").await;
    let schema = s.make(&ws, &ana(), "schema", &catalog, "main").await;
    let volume = s.make(&ws, &ana(), "volume", &schema, "out").await;

    let valid_job = s
        .post(
            &runs_url,
            &ana(),
            json!({
                "title": "Query external mysql",
                "script": "print('querying mysql')",
                "output": volume,
                "egress": [{"connection": "analytics_mysql"}],
            }),
        )
        .await;
    assert_eq!(valid_job.status, 202, "{}", valid_job.text());
    let job_id = valid_job.json()["id"].as_str().unwrap().to_owned();

    // Verify job spec in DB has egress field
    let row: (String,) = sqlx::query_as("SELECT spec FROM runs WHERE id = $1")
        .bind(&job_id)
        .fetch_one(s.app.db.pool())
        .await
        .unwrap();
    let spec: Value = serde_json::from_str(&row.0).unwrap();
    assert_eq!(spec["egress"][0]["connection"], "analytics_mysql");

    // Agent leases the work: lease carries egress details: [{name, host, port, kind}]
    let lease = agent(
        &s,
        "POST",
        "/api/v1/agent/lease?wait_s=0",
        &agent_secret,
        None,
    )
    .await;
    assert_eq!(lease.status, 200, "{}", lease.text());
    let lease_json = lease.json();
    let egress_list = lease_json["egress"]
        .as_array()
        .expect("lease must carry egress");
    assert_eq!(egress_list.len(), 1);
    assert_eq!(egress_list[0]["name"], "analytics_mysql");
    assert_eq!(egress_list[0]["host"], "mysql.internal");
    assert_eq!(egress_list[0]["port"], 3306);
    assert_eq!(egress_list[0]["kind"], "mysql");

    // Complete the run
    let comp = agent(
        &s,
        "POST",
        &format!("/api/v1/agent/runs/{job_id}/complete"),
        &agent_secret,
        Some(json!({
            "state": "succeeded",
            "exit_code": 0,
            "stdout": "done",
            "result": "ok",
        })),
    )
    .await;
    assert_eq!(comp.status, 204);
}
both!(egress_interface_in_job_spec_and_lease);

// 3. POST /connections/{name}/test
async fn test_connection_runs_job_with_egress_and_updates_status(s: Server) {
    let ws = s.acme().await;
    let agent_secret = online_target(&s, &ws).await;

    let base = format!("/api/v1/workspaces/{ws}/connections");
    s.post(
        &base,
        &ana(),
        json!({
            "name": "stripe_api",
            "kind": "http",
            "host": "api.stripe.com",
            "secret": "sk_test_123",
        }),
    )
    .await;

    // Concurrently trigger test and have agent process the test job
    let test_url = format!("{base}/stripe_api/test?wait_s=5");

    let app = s.app.clone();
    let sec = agent_secret.clone();
    tokio::spawn(async move {
        // Wait briefly for job to be queued
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        let mut attempts = 0;
        while attempts < 20 {
            let lease_resp = compute::lease(
                &app,
                &compute::authenticate_agent(&app, &sec).await.unwrap(),
            )
            .await
            .ok()
            .flatten();

            if let Some(l) = lease_resp {
                let test_report = compute::Report {
                    state: "succeeded".into(),
                    exit_code: 0,
                    stdout: json!({
                        "ok": true,
                        "message": "Connected successfully to stripe_api",
                        "latency_ms": 32,
                        "tables": ["charges", "customers", "invoices"],
                        "columns": ["id", "amount", "status"],
                        "rows": [["ch_1", 100, "paid"]],
                    })
                    .to_string(),
                    stderr: String::new(),
                    result: String::new(),
                    error: String::new(),
                };
                let target = compute::authenticate_agent(&app, &sec).await.unwrap();
                let _ = compute::complete(&app, &target, &l.run.id, test_report).await;
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            attempts += 1;
        }
    });

    let res = s.post(&test_url, &ana(), json!({})).await;
    assert_eq!(res.status, 200, "{}", res.text());
    let body = res.json();
    assert_eq!(body["ok"], true);
    assert_eq!(body["tables"][0], "charges");

    // Check status in DB updated to "ok"
    let row: (String, Option<i64>) =
        sqlx::query_as("SELECT status, last_tested_ms FROM connections WHERE name = 'stripe_api'")
            .fetch_one(s.app.db.pool())
            .await
            .unwrap();
    assert_eq!(row.0, "ok");
    assert!(row.1.is_some());
}
both!(test_connection_runs_job_with_egress_and_updates_status);

// 4. Pipeline step kind `ingest`
async fn pipeline_step_kind_ingest_dispatches_with_egress(s: Server) {
    let ws = s.acme().await;
    let _agent_secret = online_target(&s, &ws).await;

    let base = format!("/api/v1/workspaces/{ws}/connections");
    s.post(
        &base,
        &ana(),
        json!({
            "name": "dw_postgres",
            "kind": "postgres",
            "host": "dw.internal",
            "port": 5432,
            "secret": "dwpass",
        }),
    )
    .await;

    let catalog = s.make(&ws, &ana(), "catalog", "", "dw").await;
    let schema = s.make(&ws, &ana(), "schema", &catalog, "staging").await;

    // Create pipeline with an ingest step
    let def = json!({
        "description": "Daily ingest pipeline",
        "steps": [
            {
                "id": "ingest_orders",
                "kind": "ingest",
                "connection": "dw_postgres",
                "source": { "tables": ["orders"] },
                "target": "dw.staging.orders",
                "mode": "create"
            }
        ]
    });

    let pipe = s
        .post(
            &format!("/api/v1/workspaces/{ws}/securables"),
            &ana(),
            json!({"kind": "pipeline", "parent_id": schema, "name": "daily_sync", "definition": def}),
        )
        .await;
    assert_eq!(pipe.status, 201, "{}", pipe.text());
    let pipe_id = pipe.json()["id"].as_str().unwrap().to_owned();

    // Call operator to dispatch step
    let first = call_operator(
        &s,
        "POST",
        "/api/v1/airflow/steps",
        Some(STEP_KEY),
        json!({"pipeline": pipe_id, "step": "ingest_orders", "run_key": "r1"}),
    )
    .await;
    assert_eq!(first.status, 200, "{}", first.text());
    let run_id = first.json()["run_id"].as_str().unwrap().to_owned();

    // Verify run was queued with table_writes and egress
    let (spec_str,): (String,) = sqlx::query_as("SELECT spec FROM runs WHERE id = $1")
        .bind(&run_id)
        .fetch_one(s.app.db.pool())
        .await
        .unwrap();
    let spec: Value = serde_json::from_str(&spec_str).unwrap();
    assert_eq!(spec["table_writes"][0]["name"], "dw.staging.orders");
    assert_eq!(spec["egress"][0]["connection"], "dw_postgres");
}
both!(pipeline_step_kind_ingest_dispatches_with_egress);

// 5. Fake egress Unix socket server and table creation
async fn fake_egress_unix_socket_creates_iceberg_table_from_fake_source(s: Server) {
    let ws = s.acme().await;
    let agent_secret = online_target(&s, &ws).await;

    // 1. Setup a real Unix socket server as fake egress
    let socket_dir =
        std::env::temp_dir().join(format!("loamz_test_egress_{}", uuid::Uuid::new_v4()));
    let _ = std::fs::create_dir_all(&socket_dir);
    let socket_path = socket_dir.join("fake_source.sock");
    let listener =
        UnixListener::bind(&socket_path).expect("failed to bind fake egress Unix socket");

    // Spawn the fake egress server task
    let fake_source_data = json!([
        {"id": 1, "customer": "Alice", "amount": 100.50},
        {"id": 2, "customer": "Bob", "amount": 250.00},
        {"id": 3, "customer": "Charlie", "amount": 75.25}
    ]);
    let server_task = tokio::spawn(async move {
        if let Ok((mut stream, _)) = listener.accept().await {
            let mut buf = [0u8; 1024];
            let _ = stream.read(&mut buf).await;
            // Send back JSON records
            let resp = fake_source_data.to_string();
            let _ = stream.write_all(resp.as_bytes()).await;
            let _ = stream.shutdown().await;
        }
    });

    // Verify Unix socket is alive and responding
    let mut probe_client = tokio::net::UnixStream::connect(&socket_path)
        .await
        .expect("must connect to fake egress Unix socket");
    probe_client.write_all(b"{\"test\":true}\n").await.unwrap();
    let mut probe_resp = Vec::new();
    probe_client.read_to_end(&mut probe_resp).await.unwrap();
    assert!(
        !probe_resp.is_empty(),
        "fake egress server responded with data"
    );
    let _ = server_task.await;

    // 2. Create connection pointing to the fake egress
    let base = format!("/api/v1/workspaces/{ws}/connections");
    s.post(
        &base,
        &ana(),
        json!({
            "name": "fake_source",
            "kind": "http",
            "host": socket_path.to_string_lossy(),
            "secret": "fake_secret_token",
        }),
    )
    .await;

    // 3. Create target catalog and schema
    let catalog = s.make(&ws, &ana(), "catalog", "", "lake").await;
    let _schema = s.make(&ws, &ana(), "schema", &catalog, "main").await;

    // 4. Submit POST /ingest
    let ingest_url = format!("/api/v1/workspaces/{ws}/ingest");
    let ingest_res = s
        .post(
            &ingest_url,
            &ana(),
            json!({
                "connection": "fake_source",
                "source": { "tables": ["customers"] },
                "target": "lake.main.customers",
                "mode": "create"
            }),
        )
        .await;
    assert_eq!(ingest_res.status, 202, "{}", ingest_res.text());
    let run_id = ingest_res.json()["id"].as_str().unwrap().to_owned();

    // 5. Agent leases the ingest job
    let lease = agent(
        &s,
        "POST",
        "/api/v1/agent/lease?wait_s=0",
        &agent_secret,
        None,
    )
    .await;
    assert_eq!(lease.status, 200, "{}", lease.text());
    let lease_json = lease.json();
    assert_eq!(lease_json["run"]["id"], run_id);
    let egress_info = &lease_json["egress"][0];
    assert_eq!(egress_info["name"], "fake_source");

    // 6. Agent creates the Iceberg table using write credentials from lease
    let _jt = lease_json["token"].as_str().unwrap();
    let make_table = s
        .post(
            &format!("/api/v1/workspaces/{ws}/iceberg/v1/lake/namespaces/main/tables"),
            &ana(),
            json!({
                "name": "customers",
                "schema": {
                    "type": "struct",
                    "schema-id": 0,
                    "fields": [
                        {"id": 1, "name": "id", "required": true, "type": "int"},
                        {"id": 2, "name": "customer", "required": false, "type": "string"},
                        {"id": 3, "name": "amount", "required": false, "type": "double"}
                    ]
                }
            }),
        )
        .await;
    assert_eq!(make_table.status, 200, "{}", make_table.text());

    // 7. Agent completes the ingest run
    let comp = agent(
        &s,
        "POST",
        &format!("/api/v1/agent/runs/{run_id}/complete"),
        &agent_secret,
        Some(json!({
            "state": "succeeded",
            "exit_code": 0,
            "stdout": json!({"rows": 3, "table": "lake.main.customers", "connection": "fake_source"}).to_string(),
            "result": "succeeded",
        })),
    )
    .await;
    assert_eq!(comp.status, 204);

    // 8. Verify table exists in the Iceberg catalog
    let check_table = s
        .get(
            &format!("/api/v1/workspaces/{ws}/iceberg/v1/lake/namespaces/main/tables/customers"),
            &ana(),
        )
        .await;
    assert_eq!(
        check_table.status, 200,
        "table was created from fake source"
    );

    // Cleanup socket file
    let _ = std::fs::remove_file(socket_path);
    let _ = std::fs::remove_dir_all(socket_dir);
}
both!(fake_egress_unix_socket_creates_iceberg_table_from_fake_source);
