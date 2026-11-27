//! Lineage end to end (proposal 0020): recording edges on run completion, deduplication,
//! visibility rules ensuring forbidden objects never leak, pipeline integration, and drop/erase cleanup.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::too_many_lines)]

use axum::body::Body;

use crate::common::{Server, Who, ana, bob, fresh_db, server};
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

struct Lab {
    ws: String,
    schema: String,
    target_secret: String,
}

async fn attach(s: &Server, ws: &str) -> String {
    let r = s
        .post(
            &format!("/api/v1/workspaces/{ws}/compute/targets"),
            &ana(),
            json!({"name": "worker", "max_memory_mb": 2048, "max_cpu_millis": 1000}),
        )
        .await;
    assert_eq!(r.status, 201, "{}", r.text());
    let secret = r.json()["secret"].as_str().unwrap().to_owned();
    compute::authenticate_agent(&s.app, &secret).await.unwrap();
    secret
}

async fn setup_lab(s: &Server) -> Lab {
    let ws = s.acme().await;
    let secret = attach(s, &ws).await;
    let c = s.make(&ws, &ana(), "catalog", "", "sales").await;
    let sc = s.make(&ws, &ana(), "schema", &c, "raw").await;
    Lab {
        ws,
        schema: sc,
        target_secret: secret,
    }
}

async fn run_sql(s: &Server, ws: &str, who: &Who, sql: &str, secret: &str) -> String {
    let r = s
        .post(
            &format!("/api/v1/workspaces/{ws}/sql/statements"),
            who,
            json!({"sql": sql, "wait_s": 0}),
        )
        .await;
    assert!(r.status == 200 || r.status == 202, "{}", r.text());
    let run_id = r.json()["id"].as_str().unwrap().to_owned();

    let lease = s
        .send(
            "POST",
            "/api/v1/agent/lease?wait_s=0",
            Some(secret),
            Body::empty(),
        )
        .await;
    assert_eq!(lease.status, 200, "{}", lease.text());
    assert_eq!(lease.json()["run"]["id"].as_str().unwrap(), run_id);

    let rows = json!({"columns": [], "rows": []}).to_string();
    let done = s
        .send(
            "POST",
            &format!("/api/v1/agent/runs/{run_id}/complete"),
            Some(secret),
            Body::from(json!({"state": "succeeded", "exit_code": 0, "result": rows}).to_string()),
        )
        .await;
    assert_eq!(done.status, 204, "{}", done.text());
    run_id
}

async fn run_job(s: &Server, ws: &str, who: &Who, job: Value, secret: &str) -> String {
    let r = s
        .post(&format!("/api/v1/workspaces/{ws}/runs"), who, job)
        .await;
    assert_eq!(r.status, 202, "{}", r.text());
    let run_id = r.json()["id"].as_str().unwrap().to_owned();

    let lease = s
        .send(
            "POST",
            "/api/v1/agent/lease?wait_s=0",
            Some(secret),
            Body::empty(),
        )
        .await;
    assert_eq!(lease.status, 200, "{}", lease.text());
    assert_eq!(lease.json()["run"]["id"].as_str().unwrap(), run_id);

    let done = s
        .send(
            "POST",
            &format!("/api/v1/agent/runs/{run_id}/complete"),
            Some(secret),
            Body::from(json!({"state": "succeeded", "exit_code": 0, "result": "{}"}).to_string()),
        )
        .await;
    assert_eq!(done.status, 204, "{}", done.text());
    run_id
}

// 1. A statement that reads two tables and writes one records both edges once.
async fn statement_reads_two_and_writes_one(s: Server) {
    let l = setup_lab(&s).await;
    let t_src1 = s.make(&l.ws, &ana(), "table", &l.schema, "src1").await;
    let t_src2 = s.make(&l.ws, &ana(), "table", &l.schema, "src2").await;
    let t_dest = s.make(&l.ws, &ana(), "table", &l.schema, "dest").await;

    // Self-join src1 and join src2; insert into dest
    let sql = "INSERT INTO sales.raw.dest SELECT a.id, b.name FROM sales.raw.src1 a JOIN sales.raw.src1 a2 ON a.id = a2.id JOIN sales.raw.src2 b ON a.id = b.id";
    let run_id = run_sql(&s, &l.ws, &ana(), sql, &l.target_secret).await;

    let r = s
        .get(
            &format!("/api/v1/workspaces/{}/securables/{}/lineage", l.ws, t_dest),
            &ana(),
        )
        .await;
    assert_eq!(r.status, 200, "{}", r.text());
    let graph = r.json();
    let nodes = graph["nodes"].as_array().unwrap();
    let edges = graph["edges"].as_array().unwrap();

    assert_eq!(nodes.len(), 3, "dest, src1, and src2");
    assert_eq!(
        edges.len(),
        2,
        "both edges src1->dest and src2->dest recorded once"
    );

    let e1 = edges.iter().find(|e| e["src"] == t_src1).unwrap();
    assert_eq!(e1["dst"], t_dest);
    assert_eq!(e1["via"]["kind"], "run");
    assert_eq!(e1["via"]["id"], run_id);
    assert_eq!(e1["count"], 1);

    let e2 = edges.iter().find(|e| e["src"] == t_src2).unwrap();
    assert_eq!(e2["dst"], t_dest);
    assert_eq!(e2["via"]["kind"], "run");
    assert_eq!(e2["count"], 1);
}
both!(statement_reads_two_and_writes_one);

// 2. The chain test: two people, a table only one may see in a chain a -> b -> c: the other sees a to c cut at b (nothing leaks).
async fn chain_visibility_cut_at_hidden_table(s: Server) {
    let l = setup_lab(&s).await;
    let t_a = s.make(&l.ws, &ana(), "table", &l.schema, "tbl_a").await;
    let t_b = s.make(&l.ws, &ana(), "table", &l.schema, "tbl_b").await;
    let t_c = s.make(&l.ws, &ana(), "table", &l.schema, "tbl_c").await;

    // ana sets up edges: a -> b, then b -> c
    let sql_ab = "INSERT INTO sales.raw.tbl_b SELECT * FROM sales.raw.tbl_a";
    run_sql(&s, &l.ws, &ana(), sql_ab, &l.target_secret).await;

    let sql_bc = "INSERT INTO sales.raw.tbl_c SELECT * FROM sales.raw.tbl_b";
    run_sql(&s, &l.ws, &ana(), sql_bc, &l.target_secret).await;

    // ana (owner) sees full chain
    let r_ana = s
        .get(
            &format!("/api/v1/workspaces/{}/securables/{}/lineage", l.ws, t_a),
            &ana(),
        )
        .await;
    assert_eq!(r_ana.status, 200);
    assert_eq!(r_ana.json()["nodes"].as_array().unwrap().len(), 3);
    assert_eq!(r_ana.json()["edges"].as_array().unwrap().len(), 2);

    // bob is assigned to workspace, given role reader on table a and table c ONLY
    s.assign(&l.ws, &[&bob()]).await;
    s.grant(&l.ws, &ana(), &t_a, "user:bob", "reader").await;
    s.grant(&l.ws, &ana(), &t_c, "user:bob", "reader").await;
    // NOTE: bob has NO privilege on t_b!

    // bob asks for lineage of a: sees a, but the chain is cut at b. b and c are never returned.
    let r_bob_a = s
        .get(
            &format!("/api/v1/workspaces/{}/securables/{}/lineage", l.ws, t_a),
            &bob(),
        )
        .await;
    assert_eq!(r_bob_a.status, 200, "{}", r_bob_a.text());
    let g_bob_a = r_bob_a.json();
    let nodes_bob_a = g_bob_a["nodes"].as_array().unwrap();
    let edges_bob_a = g_bob_a["edges"].as_array().unwrap();
    assert_eq!(nodes_bob_a.len(), 1, "only a is visible to bob");
    assert_eq!(nodes_bob_a[0]["id"], t_a);
    assert!(
        edges_bob_a.is_empty(),
        "edge a->b is cut because b is not visible"
    );

    // bob asks for lineage of c: sees c, but the chain is cut at b. b and a are never returned.
    let r_bob_c = s
        .get(
            &format!("/api/v1/workspaces/{}/securables/{}/lineage", l.ws, t_c),
            &bob(),
        )
        .await;
    assert_eq!(r_bob_c.status, 200);
    let g_bob_c = r_bob_c.json();
    let nodes_bob_c = g_bob_c["nodes"].as_array().unwrap();
    let edges_bob_c = g_bob_c["edges"].as_array().unwrap();
    assert_eq!(nodes_bob_c.len(), 1, "only c is visible to bob");
    assert_eq!(nodes_bob_c[0]["id"], t_c);
    assert!(
        edges_bob_c.is_empty(),
        "edge b->c is cut because b is not visible"
    );

    // bob asks for lineage of b directly: 404
    let r_bob_b = s
        .get(
            &format!("/api/v1/workspaces/{}/securables/{}/lineage", l.ws, t_b),
            &bob(),
        )
        .await;
    assert_eq!(r_bob_b.status, 404, "bob cannot even browse b");
}
both!(chain_visibility_cut_at_hidden_table);

// 3. Direction and depth filtering
async fn direction_and_depth(s: Server) {
    let l = setup_lab(&s).await;
    let t_a = s.make(&l.ws, &ana(), "table", &l.schema, "node_a").await;
    let t_b = s.make(&l.ws, &ana(), "table", &l.schema, "node_b").await;
    let t_c = s.make(&l.ws, &ana(), "table", &l.schema, "node_c").await;

    run_sql(
        &s,
        &l.ws,
        &ana(),
        "INSERT INTO sales.raw.node_b SELECT * FROM sales.raw.node_a",
        &l.target_secret,
    )
    .await;
    run_sql(
        &s,
        &l.ws,
        &ana(),
        "INSERT INTO sales.raw.node_c SELECT * FROM sales.raw.node_b",
        &l.target_secret,
    )
    .await;

    // From node_b looking UP (where it comes from): should see node_a
    let up = s
        .get(
            &format!(
                "/api/v1/workspaces/{}/securables/{}/lineage?direction=up",
                l.ws, t_b
            ),
            &ana(),
        )
        .await
        .json();
    let up_nodes = up["nodes"].as_array().unwrap();
    assert_eq!(up_nodes.len(), 2, "b and a");
    assert!(up_nodes.iter().any(|n| n["id"] == t_a));
    assert!(!up_nodes.iter().any(|n| n["id"] == t_c));

    // From node_b looking DOWN (where it goes to): should see node_c
    let down = s
        .get(
            &format!(
                "/api/v1/workspaces/{}/securables/{}/lineage?direction=down",
                l.ws, t_b
            ),
            &ana(),
        )
        .await
        .json();
    let down_nodes = down["nodes"].as_array().unwrap();
    assert_eq!(down_nodes.len(), 2, "b and c");
    assert!(down_nodes.iter().any(|n| n["id"] == t_c));
    assert!(!down_nodes.iter().any(|n| n["id"] == t_a));

    // From node_a with depth=1: only sees b, not c
    let d1 = s
        .get(
            &format!(
                "/api/v1/workspaces/{}/securables/{}/lineage?direction=down&depth=1",
                l.ws, t_a
            ),
            &ana(),
        )
        .await
        .json();
    let d1_nodes = d1["nodes"].as_array().unwrap();
    assert_eq!(d1_nodes.len(), 2, "a and immediate child b");
    assert!(!d1_nodes.iter().any(|n| n["id"] == t_c));
}
both!(direction_and_depth);

// 4. Jobs, imports, and maintenance
async fn jobs_imports_and_maintenance(s: Server) {
    let l = setup_lab(&s).await;
    let vol = s.make(&l.ws, &ana(), "volume", &l.schema, "inbox").await;
    let tbl = s.make(&l.ws, &ana(), "table", &l.schema, "imported").await;

    // Import from volume to table
    let import_job = json!({
        "title": "Import inbox to imported",
        "script": "print('importing')",
        "inputs": [vol],
        "table_writes": ["sales.raw.imported"],
    });
    run_job(&s, &l.ws, &ana(), import_job, &l.target_secret).await;

    // Check lineage: edge from volume to table
    let r = s
        .get(
            &format!("/api/v1/workspaces/{}/securables/{}/lineage", l.ws, tbl),
            &ana(),
        )
        .await;
    assert_eq!(r.status, 200);
    let edges = r.json()["edges"].as_array().unwrap().clone();
    assert_eq!(edges.len(), 1);
    assert_eq!(edges[0]["src"], vol);
    assert_eq!(edges[0]["dst"], tbl);

    // Maintenance job on imported table records NO edges
    let maint_job = json!({
        "title": "Compact sales.raw.imported",
        "script": "print('compact')",
        "action": "compact",
        "table_writes": ["sales.raw.imported"],
    });
    run_job(&s, &l.ws, &ana(), maint_job, &l.target_secret).await;

    let r_after_maint = s
        .get(
            &format!("/api/v1/workspaces/{}/securables/{}/lineage", l.ws, tbl),
            &ana(),
        )
        .await;
    let edges_after = r_after_maint.json()["edges"].as_array().unwrap().clone();
    assert_eq!(edges_after.len(), 1, "maintenance recorded no new edges");
}
both!(jobs_imports_and_maintenance);

// 5. Pipeline step runs contribute edges with via = pipeline and deduplicate across runs
async fn pipeline_step_edges(s: Server) {
    let l = setup_lab(&s).await;
    let _t_src = s.make(&l.ws, &ana(), "table", &l.schema, "pipe_src").await;
    let t_dst = s.make(&l.ws, &ana(), "table", &l.schema, "pipe_dst").await;

    // Create a pipeline
    let p_def = json!({
        "description": "etl",
        "schedule": "0 2 * * *",
        "steps": [
            {"id": "step1", "kind": "sql", "sql": "INSERT INTO sales.raw.pipe_dst SELECT * FROM sales.raw.pipe_src"}
        ]
    });
    let p_resp = s
        .post(
            &format!("/api/v1/workspaces/{}/securables", l.ws),
            &ana(),
            json!({"kind": "pipeline", "parent_id": l.schema, "name": "daily_etl", "definition": p_def}),
        )
        .await;
    assert_eq!(p_resp.status, 201);
    let pipeline_id = p_resp.json()["id"].as_str().unwrap().to_owned();

    // Run 1: step of pipeline
    let run1_id = {
        let r = s
            .post(
                &format!("/api/v1/workspaces/{}/sql/statements", l.ws),
                &ana(),
                json!({"sql": "INSERT INTO sales.raw.pipe_dst SELECT * FROM sales.raw.pipe_src", "wait_s": 0}),
            )
            .await;
        assert!(r.status == 200 || r.status == 202);
        r.json()["id"].as_str().unwrap().to_owned()
    };
    sqlx::query(
        "INSERT INTO pipeline_step_runs (pipeline_id, run_key, run_id, created_ms) VALUES ($1, $2, $3, 1)",
    )
    .bind(&pipeline_id)
    .bind("run1.step1.1")
    .bind(&run1_id)
    .execute(s.app.db.pool())
    .await
    .unwrap();

    let lease1 = s
        .send(
            "POST",
            "/api/v1/agent/lease?wait_s=0",
            Some(&l.target_secret),
            Body::empty(),
        )
        .await;
    assert_eq!(lease1.status, 200);
    assert_eq!(lease1.json()["run"]["id"].as_str().unwrap(), run1_id);
    let done1 = s
        .send(
            "POST",
            &format!("/api/v1/agent/runs/{run1_id}/complete"),
            Some(&l.target_secret),
            Body::from(json!({"state": "succeeded", "exit_code": 0, "result": "{\"columns\":[],\"rows\":[]}"}).to_string()),
        )
        .await;
    assert_eq!(done1.status, 204);

    // Run 2: next run of the pipeline step
    let run2_id = {
        let r = s
            .post(
                &format!("/api/v1/workspaces/{}/sql/statements", l.ws),
                &ana(),
                json!({"sql": "INSERT INTO sales.raw.pipe_dst SELECT * FROM sales.raw.pipe_src", "wait_s": 0}),
            )
            .await;
        assert!(r.status == 200 || r.status == 202);
        r.json()["id"].as_str().unwrap().to_owned()
    };
    sqlx::query(
        "INSERT INTO pipeline_step_runs (pipeline_id, run_key, run_id, created_ms) VALUES ($1, $2, $3, 2)",
    )
    .bind(&pipeline_id)
    .bind("run2.step1.1")
    .bind(&run2_id)
    .execute(s.app.db.pool())
    .await
    .unwrap();

    let lease2 = s
        .send(
            "POST",
            "/api/v1/agent/lease?wait_s=0",
            Some(&l.target_secret),
            Body::empty(),
        )
        .await;
    assert_eq!(lease2.status, 200);
    assert_eq!(lease2.json()["run"]["id"].as_str().unwrap(), run2_id);
    let done2 = s
        .send(
            "POST",
            &format!("/api/v1/agent/runs/{run2_id}/complete"),
            Some(&l.target_secret),
            Body::from(json!({"state": "succeeded", "exit_code": 0, "result": "{\"columns\":[],\"rows\":[]}"}).to_string()),
        )
        .await;
    assert_eq!(done2.status, 204);

    // Query lineage: via must be pipeline, and deduplicated into count = 2!
    let r = s
        .get(
            &format!("/api/v1/workspaces/{}/securables/{}/lineage", l.ws, t_dst),
            &ana(),
        )
        .await;
    assert_eq!(r.status, 200);
    let edges = r.json()["edges"].as_array().unwrap().clone();
    assert_eq!(edges.len(), 1, "deduplicated into one pipeline edge");
    let pipe_edge = &edges[0];
    assert_eq!(pipe_edge["via"]["kind"], "pipeline");
    assert_eq!(pipe_edge["via"]["id"], pipeline_id);
    assert_eq!(pipe_edge["via"]["name"], "daily_etl");
    assert_eq!(pipe_edge["count"], 2, "count incremented on duplicate run");
}
both!(pipeline_step_edges);

// 6. Drop and erase: edges of a dropped securable are removed with it
async fn drop_removes_lineage_edges(s: Server) {
    let l = setup_lab(&s).await;
    let t_a = s.make(&l.ws, &ana(), "table", &l.schema, "drop_a").await;
    let t_b = s.make(&l.ws, &ana(), "table", &l.schema, "drop_b").await;

    run_sql(
        &s,
        &l.ws,
        &ana(),
        "INSERT INTO sales.raw.drop_b SELECT * FROM sales.raw.drop_a",
        &l.target_secret,
    )
    .await;

    // Verify edge exists
    let r1 = s
        .get(
            &format!("/api/v1/workspaces/{}/securables/{}/lineage", l.ws, t_b),
            &ana(),
        )
        .await;
    assert_eq!(r1.json()["edges"].as_array().unwrap().len(), 1);

    // Drop table drop_a
    let del = s
        .delete(
            &format!("/api/v1/workspaces/{}/securables/{}", l.ws, t_a),
            &ana(),
        )
        .await;
    assert!(del.status == 202 || del.status == 204, "{}", del.text());

    // Trigger lifecycle tasks so remove_subtree runs
    loamz_data_server::governance::lifecycle::service::run_once(
        &s.app,
        loamz_data_server::kernel::now_ms(),
    )
    .await
    .unwrap();

    // Lineage of drop_b now has no edges connected to drop_a
    let r2 = s
        .get(
            &format!("/api/v1/workspaces/{}/securables/{}/lineage", l.ws, t_b),
            &ana(),
        )
        .await;
    assert_eq!(r2.status, 200);
    assert!(
        r2.json()["edges"].as_array().unwrap().is_empty(),
        "edge was removed when drop_a was dropped"
    );
}
both!(drop_removes_lineage_edges);
