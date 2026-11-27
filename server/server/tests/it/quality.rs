//! Data quality check steps (proposal 0019):
//! A pipeline check step that evaluates an expect condition, fails or warns, and records quality results.
//! The table quality route shows latest results and run history for checks that name the table.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::too_many_lines)]

use axum::body::Body;
use serde_json::{Value, json};

use crate::common::{STEP_KEY, Server, ana, bob, fresh_db, server};
use loamz_data_server::compute::service as compute;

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

async fn online_target(s: &Server, ws: &str) -> String {
    let target = s
        .post(
            &format!("/api/v1/workspaces/{ws}/compute/targets"),
            &ana(),
            json!({"name": "pipeline-worker", "max_memory_mb": 512, "max_cpu_millis": 1000}),
        )
        .await;
    assert_eq!(target.status, 201, "{}", target.text());
    let secret = target.json()["secret"].as_str().unwrap().to_owned();
    compute::authenticate_agent(&s.app, &secret).await.unwrap();
    secret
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

async fn setup_table(s: &Server, ws: &str) -> (String, String) {
    let catalog = s.make(ws, &ana(), "catalog", "", "etl").await;
    let schema = s.make(ws, &ana(), "schema", &catalog, "main").await;
    let table = s.table(ws, &ana(), &schema, "orders", "normal").await;
    (schema, table)
}

async fn pipeline_quality_check_pass_fail_and_warn(s: Server) {
    let ws = s.acme().await;
    s.assign(&ws, &[&bob()]).await;
    let (schema, table_id) = setup_table(&s, &ws).await;
    let secret = online_target(&s, &ws).await;

    // 1. Create pipeline with check step (on_fail: "fail")
    let p_def = json!({
        "description": "orders check pipeline",
        "steps": [
            {
                "id": "check_nulls",
                "kind": "check",
                "sql": "SELECT count(*) AS bad FROM etl.main.orders WHERE id IS NULL",
                "expect": {"column": "bad", "op": "==", "value": 0},
                "on_fail": "fail"
            }
        ]
    });
    let made = s
        .post(
            &format!("/api/v1/workspaces/{ws}/securables"),
            &ana(),
            json!({"kind": "pipeline", "parent_id": schema, "name": "quality_pipe", "definition": p_def}),
        )
        .await;
    assert_eq!(made.status, 201, "{}", made.text());
    let pipeline_id = made.json()["id"].as_str().unwrap().to_owned();

    // Verify initial table quality route: check appears with latest: null
    let qual_init = s
        .get(
            &format!("/api/v1/workspaces/{ws}/tables/{table_id}/quality"),
            &ana(),
        )
        .await;
    assert_eq!(qual_init.status, 200, "{}", qual_init.text());
    let qj = qual_init.json();
    assert_eq!(qj["checks"].as_array().unwrap().len(), 1);
    assert_eq!(qj["checks"][0]["step_id"], "check_nulls");
    assert!(qj["checks"][0]["latest"].is_null());
    assert_eq!(qj["history"].as_array().unwrap().len(), 0);

    // --- PASS SCENARIO ---
    // Operator dispatches check step
    let dispatched = call_operator(
        &s,
        "POST",
        "/api/v1/airflow/steps",
        Some(STEP_KEY),
        json!({"pipeline": pipeline_id, "step": "check_nulls", "run_key": "run_1:check_nulls:1"}),
    )
    .await;
    assert_eq!(dispatched.status, 200, "{}", dispatched.text());
    let run_id = dispatched.json()["run_id"].as_str().unwrap().to_owned();

    // Agent leases and completes the run with 0 bad rows (matches expect bad == 0)
    let lease = agent(&s, "POST", "/api/v1/agent/lease", &secret, None).await;
    assert_eq!(lease.status, 200, "{}", lease.text());
    assert_eq!(lease.json()["run"]["id"], run_id);

    let rows_good = json!({
        "columns": [{"name": "bad", "type": "BIGINT"}],
        "rows": [[0]],
        "truncated": false
    })
    .to_string();
    let done = agent(
        &s,
        "POST",
        &format!("/api/v1/agent/runs/{run_id}/complete"),
        &secret,
        Some(json!({"state": "succeeded", "exit_code": 0, "result": rows_good})),
    )
    .await;
    assert_eq!(done.status, 204, "{}", done.text());

    // Operator checks step status: finished and succeeded
    let status_pass = call_operator(
        &s,
        "GET",
        &format!("/api/v1/airflow/steps/{run_id}"),
        Some(STEP_KEY),
        json!({}),
    )
    .await;
    assert_eq!(status_pass.status, 200, "{}", status_pass.text());
    assert_eq!(status_pass.json()["finished"], true);
    assert_eq!(status_pass.json()["state"], "succeeded");

    // Table quality route shows latest passed = true
    let qual_pass = s
        .get(
            &format!("/api/v1/workspaces/{ws}/tables/{table_id}/quality"),
            &ana(),
        )
        .await
        .json();
    assert_eq!(qual_pass["checks"][0]["latest"]["passed"], true);
    assert_eq!(qual_pass["checks"][0]["latest"]["value"], "0");
    assert_eq!(qual_pass["history"].as_array().unwrap().len(), 1);
    assert_eq!(qual_pass["history"][0]["passed"], true);

    // --- FAIL SCENARIO (on_fail: fail) ---
    let dispatched_fail = call_operator(
        &s,
        "POST",
        "/api/v1/airflow/steps",
        Some(STEP_KEY),
        json!({"pipeline": pipeline_id, "step": "check_nulls", "run_key": "run_2:check_nulls:1"}),
    )
    .await;
    assert_eq!(dispatched_fail.status, 200, "{}", dispatched_fail.text());
    let run_id_fail = dispatched_fail.json()["run_id"]
        .as_str()
        .unwrap()
        .to_owned();

    let lease_fail = agent(&s, "POST", "/api/v1/agent/lease", &secret, None).await;
    assert_eq!(lease_fail.status, 200);
    assert_eq!(lease_fail.json()["run"]["id"], run_id_fail);

    let rows_bad = json!({
        "columns": [{"name": "bad", "type": "BIGINT"}],
        "rows": [[5]],
        "truncated": false
    })
    .to_string();
    let done_fail = agent(
        &s,
        "POST",
        &format!("/api/v1/agent/runs/{run_id_fail}/complete"),
        &secret,
        Some(json!({"state": "succeeded", "exit_code": 0, "result": rows_bad})),
    )
    .await;
    assert_eq!(done_fail.status, 204);

    // Operator checks step status: failing check makes the Loamz run failed with clear message
    let status_fail = call_operator(
        &s,
        "GET",
        &format!("/api/v1/airflow/steps/{run_id_fail}"),
        Some(STEP_KEY),
        json!({}),
    )
    .await;
    assert_eq!(status_fail.status, 200, "{}", status_fail.text());
    assert_eq!(status_fail.json()["finished"], true);
    assert_eq!(status_fail.json()["state"], "failed");
    assert!(
        status_fail.json()["error"]
            .as_str()
            .unwrap()
            .contains("expected bad == 0, got 5")
    );

    // Table quality route shows latest passed = false and history has 2 items
    let qual_fail = s
        .get(
            &format!("/api/v1/workspaces/{ws}/tables/{table_id}/quality"),
            &ana(),
        )
        .await
        .json();
    assert_eq!(qual_fail["checks"][0]["latest"]["passed"], false);
    assert_eq!(qual_fail["checks"][0]["latest"]["value"], "5");
    assert_eq!(qual_fail["history"].as_array().unwrap().len(), 2);
    assert_eq!(qual_fail["history"][0]["passed"], false);

    // --- WARN SCENARIO (on_fail: warn) ---
    // Update pipeline check step to on_fail: "warn"
    let p_def_warn = json!({
        "description": "orders check pipeline",
        "steps": [
            {
                "id": "check_nulls",
                "kind": "check",
                "sql": "SELECT count(*) AS bad FROM etl.main.orders WHERE id IS NULL",
                "expect": {"column": "bad", "op": "==", "value": 0},
                "on_fail": "warn"
            }
        ]
    });
    let updated = s
        .put(
            &format!("/api/v1/workspaces/{ws}/pipelines/{pipeline_id}"),
            &ana(),
            p_def_warn,
        )
        .await;
    assert_eq!(updated.status, 200, "{}", updated.text());

    let dispatched_warn = call_operator(
        &s,
        "POST",
        "/api/v1/airflow/steps",
        Some(STEP_KEY),
        json!({"pipeline": pipeline_id, "step": "check_nulls", "run_key": "run_3:check_nulls:1"}),
    )
    .await;
    assert_eq!(dispatched_warn.status, 200);
    let run_id_warn = dispatched_warn.json()["run_id"]
        .as_str()
        .unwrap()
        .to_owned();

    let lease_warn = agent(&s, "POST", "/api/v1/agent/lease", &secret, None).await;
    assert_eq!(lease_warn.status, 200);
    assert_eq!(lease_warn.json()["run"]["id"], run_id_warn);

    let rows_warn = json!({
        "columns": [{"name": "bad", "type": "BIGINT"}],
        "rows": [[3]],
        "truncated": false
    })
    .to_string();
    let done_warn = agent(
        &s,
        "POST",
        &format!("/api/v1/agent/runs/{run_id_warn}/complete"),
        &secret,
        Some(json!({"state": "succeeded", "exit_code": 0, "result": rows_warn})),
    )
    .await;
    assert_eq!(done_warn.status, 204);

    // Operator checks step status: warn check does NOT fail the Loamz run (remains succeeded)
    let status_warn = call_operator(
        &s,
        "GET",
        &format!("/api/v1/airflow/steps/{run_id_warn}"),
        Some(STEP_KEY),
        json!({}),
    )
    .await;
    assert_eq!(status_warn.status, 200, "{}", status_warn.text());
    assert_eq!(status_warn.json()["finished"], true);
    assert_eq!(status_warn.json()["state"], "succeeded");

    // Table quality route shows latest passed = false and history has 3 items
    let qual_warn = s
        .get(
            &format!("/api/v1/workspaces/{ws}/tables/{table_id}/quality"),
            &ana(),
        )
        .await
        .json();
    assert_eq!(qual_warn["checks"][0]["on_fail"], "warn");
    assert_eq!(qual_warn["checks"][0]["latest"]["passed"], false);
    assert_eq!(qual_warn["checks"][0]["latest"]["value"], "3");
    assert_eq!(qual_warn["history"].as_array().unwrap().len(), 3);
    assert_eq!(qual_warn["history"][0]["passed"], false);

    // --- PERMISSIONS ON TABLE QUALITY ROUTE ---
    // Bob cannot see table quality without SELECT
    assert_eq!(
        s.get(
            &format!("/api/v1/workspaces/{ws}/tables/{table_id}/quality"),
            &bob()
        )
        .await
        .status,
        404
    );
    // Grant SELECT to Bob
    s.grant(&ws, &ana(), &table_id, "user:bob", "reader").await;
    let bob_seen = s
        .get(
            &format!("/api/v1/workspaces/{ws}/tables/{table_id}/quality"),
            &bob(),
        )
        .await;
    assert_eq!(bob_seen.status, 200, "{}", bob_seen.text());
    // The check belongs to a pipeline Bob may not see: its statement and values stay hidden until he may.
    assert_eq!(bob_seen.json()["checks"], json!([]));
    s.grant(&ws, &ana(), &pipeline_id, "user:bob", "reader")
        .await;
    let bob_seen = s
        .get(
            &format!("/api/v1/workspaces/{ws}/tables/{table_id}/quality"),
            &bob(),
        )
        .await;
    assert_eq!(bob_seen.json()["checks"].as_array().unwrap().len(), 1);
}
both!(pipeline_quality_check_pass_fail_and_warn);

/// A check's statement and values are data: they show only to someone who may see its pipeline and read every table it asks.
async fn checks_show_only_to_those_who_may_read_all_they_ask(s: Server) {
    let ws = s.acme().await;
    s.assign(&ws, &[&bob()]).await;
    let (schema, orders) = setup_table(&s, &ws).await;
    s.table(&ws, &ana(), &schema, "salaries", "normal").await;
    let step = |id: &str, sql: &str| json!({"id": id, "kind": "check", "sql": sql, "expect": {"column": "bad", "op": "==", "value": 0}, "on_fail": "warn"});
    let made = s
        .post(
            &format!("/api/v1/workspaces/{ws}/securables"),
            &ana(),
            json!({"kind": "pipeline", "parent_id": schema, "name": "pay_checks", "definition": {"steps": [
                step("plain", "SELECT count(*) AS bad FROM etl.main.orders"),
                step("joined", "SELECT count(*) AS bad FROM etl.main.orders o JOIN etl.main.salaries s ON o.id = s.id"),
            ]}}),
        )
        .await;
    assert_eq!(made.status, 201, "{}", made.text());
    let pipeline = made.json()["id"].as_str().unwrap().to_owned();
    let url = format!("/api/v1/workspaces/{ws}/tables/{orders}/quality");
    let ids = |body: Value| {
        body["checks"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["step_id"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };

    assert_eq!(ids(s.get(&url, &ana()).await.json()), ["plain", "joined"]);
    s.grant(&ws, &ana(), &orders, "user:bob", "reader").await;
    let r = s.get(&url, &bob()).await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(
        ids(r.json()),
        Vec::<String>::new(),
        "the pipeline is not bob's to see"
    );
    s.grant(&ws, &ana(), &pipeline, "user:bob", "reader").await;
    assert_eq!(
        ids(s.get(&url, &bob()).await.json()),
        ["plain"],
        "salaries are not bob's to read"
    );
}
both!(checks_show_only_to_those_who_may_read_all_they_ask);
