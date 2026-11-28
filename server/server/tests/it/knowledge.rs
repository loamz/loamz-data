//! Knowledge-base indexing is a caller-scoped job; retrieval must recheck source grants.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    clippy::format_collect
)]

use crate::common::{Server, ana, bob, fresh_db, server};
use loamz_data_server::{
    compute::{knowledge::service as knowledge, service as compute},
    kernel::now_ms,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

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

fn definition(source: &str) -> Value {
    json!({
        "description": "team policies",
        "sources": [{"kind": "volume", "path": source, "globs": ["**/*.md"]}],
        "strategies": [{"kind": "hybrid", "chunk": {"size": 800, "overlap": 100}}, {"kind": "tree"}],
        "refresh": {"mode": "manual"},
        "embedding": "fake"
    })
}

async fn make_knowledge_base(s: &Server, ws: &str, schema: &str, source: &str) -> String {
    let response = s
        .post(
            &format!("/api/v1/workspaces/{ws}/securables"),
            &ana(),
            json!({
                "kind": "knowledge_base",
                "parent_id": schema,
                "name": "policies",
                "definition": definition(source)
            }),
        )
        .await;
    assert_eq!(response.status, 201, "{}", response.text());
    response.json()["id"].as_str().unwrap().to_owned()
}

async fn indexing_is_a_queued_job_with_declared_source_reads(s: Server) {
    let ws = s.acme().await;
    let catalog = s.make(&ws, &ana(), "catalog", "", "docs").await;
    let schema = s.make(&ws, &ana(), "schema", &catalog, "main").await;
    let source = s.make(&ws, &ana(), "volume", &schema, "handbook").await;
    let kb = make_knowledge_base(&s, &ws, &schema, "docs.main.handbook").await;

    let target = s
        .post(
            &format!("/api/v1/workspaces/{ws}/compute/targets"),
            &ana(),
            json!({"name": "knowledge-worker", "max_memory_mb": 512, "max_cpu_millis": 1000}),
        )
        .await;
    assert_eq!(target.status, 201, "{}", target.text());
    compute::authenticate_agent(&s.app, target.json()["secret"].as_str().unwrap())
        .await
        .unwrap();

    let queued = s
        .post(
            &format!("/api/v1/workspaces/{ws}/knowledge/{kb}/index"),
            &ana(),
            json!({}),
        )
        .await;
    assert_eq!(queued.status, 202, "{}", queued.text());
    let run = queued.json()["id"].as_str().unwrap().to_owned();
    let (kind, state, spec): (String, String, String) =
        sqlx::query_as("SELECT kind, state, spec FROM runs WHERE id = $1")
            .bind(run)
            .fetch_one(s.app.db.pool())
            .await
            .unwrap();
    let spec: Value = serde_json::from_str(&spec).unwrap();
    assert_eq!(kind, "job");
    assert_eq!(state, "queued");
    assert!(
        spec["reads"]
            .as_array()
            .unwrap()
            .iter()
            .any(|read| read["id"] == source),
        "the source volume must be declared as a read: {spec}"
    );
    assert_eq!(spec["table_writes"], json!([]));
    assert!(!spec["output"].as_str().unwrap_or_default().is_empty());
}

both!(indexing_is_a_queued_job_with_declared_source_reads);

async fn definitions_reject_paths_that_escape_the_source(s: Server) {
    let ws = s.acme().await;
    let catalog = s.make(&ws, &ana(), "catalog", "", "docs").await;
    let schema = s.make(&ws, &ana(), "schema", &catalog, "main").await;
    let valid = s
        .post(
            &format!("/api/v1/workspaces/{ws}/securables"),
            &ana(),
            json!({
                "kind": "knowledge_base",
                "parent_id": schema,
                "name": "safe",
                "definition": definition("docs.main.handbook")
            }),
        )
        .await;
    assert_eq!(valid.status, 201, "{}", valid.text());
    let response = s
        .post(
            &format!("/api/v1/workspaces/{ws}/securables"),
            &ana(),
            json!({
                "kind": "knowledge_base",
                "parent_id": schema,
                "name": "escape",
                "definition": definition("docs.main.handbook/../../private")
            }),
        )
        .await;
    assert_eq!(response.status, 400, "{}", response.text());
    assert!(
        response.json()["detail"]
            .as_str()
            .unwrap_or_default()
            .contains("source")
    );
}

both!(definitions_reject_paths_that_escape_the_source);

async fn put_output(s: &Server, folder: &str, path: &str, bytes: &[u8]) {
    let mut upload = s
        .app
        .places
        .begin_put(folder, path, bytes.len() as u64)
        .await
        .unwrap();
    upload.write(bytes).await.unwrap();
    upload.commit().await.unwrap();
}

fn jsonl(rows: Vec<Value>) -> Vec<u8> {
    rows.into_iter()
        .map(|row| format!("{row}\n"))
        .collect::<String>()
        .into_bytes()
}

async fn completed_index_is_searchable_only_through_current_source_grants(s: Server) {
    let ws = s.acme().await;
    s.assign(&ws, &[&bob()]).await;
    let catalog = s.make(&ws, &ana(), "catalog", "", "docs").await;
    let schema = s.make(&ws, &ana(), "schema", &catalog, "main").await;
    let source = s.make(&ws, &ana(), "volume", &schema, "handbook").await;
    let kb = make_knowledge_base(&s, &ws, &schema, "docs.main.handbook").await;
    let target_reply = s
        .post(
            &format!("/api/v1/workspaces/{ws}/compute/targets"),
            &ana(),
            json!({"name": "knowledge-worker", "max_memory_mb": 512, "max_cpu_millis": 1000}),
        )
        .await;
    assert_eq!(target_reply.status, 201, "{}", target_reply.text());
    let target =
        compute::authenticate_agent(&s.app, target_reply.json()["secret"].as_str().unwrap())
            .await
            .unwrap();

    let queued = s
        .post(
            &format!("/api/v1/workspaces/{ws}/knowledge/{kb}/index"),
            &ana(),
            json!({}),
        )
        .await;
    assert_eq!(queued.status, 202, "{}", queued.text());
    let run_id = queued.json()["id"].as_str().unwrap().to_owned();
    let shown = s
        .get(&format!("/api/v1/workspaces/{ws}/knowledge/{kb}"), &ana())
        .await
        .json();
    assert_eq!(shown["state"], "indexing");
    assert_eq!(shown["last_run"]["state"], "queued");
    let lease = compute::lease(&s.app, &target).await.unwrap().unwrap();
    assert_eq!(lease.run.id, run_id);
    let output_volume: String =
        sqlx::query_scalar("SELECT output_volume_id FROM kb_index_runs WHERE run_id = $1")
            .bind(&run_id)
            .fetch_one(s.app.db.pool())
            .await
            .unwrap();
    let output_folder: String = sqlx::query_scalar("SELECT folder FROM securables WHERE id = $1")
        .bind(output_volume)
        .fetch_one(s.app.db.pool())
        .await
        .unwrap();
    let text = "## Policy\nPolicy applies to staff.";
    let hash = Sha256::digest(text.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    let node_id = "section-policy";
    let chunk_id = "chunk-policy";
    let chunk_output = jsonl(vec![
        json!({
            "type": "document", "source_id": source, "source_kind": "volume",
            "path": "handbook/policy.md", "content_hash": hash
        }),
        json!({
            "type": "chunk", "source_id": source, "source_kind": "volume",
            "path": "handbook/policy.md", "chunk_id": chunk_id,
            "section": node_id, "title": "Policy", "text": "Policy applies to staff.",
            "tokens": ["policy", "applies", "to", "staff"], "content_hash": hash
        }),
    ]);
    let outline_output = jsonl(vec![json!({
        "source_id": source, "path": "handbook/policy.md", "node_id": node_id,
        "parent_id": "", "title": "Policy", "level": 1, "text": text,
        "content_hash": hash
    })]);
    put_output(
        &s,
        &output_folder,
        &format!("runs/{run_id}/chunks.jsonl"),
        &chunk_output,
    )
    .await;
    put_output(
        &s,
        &output_folder,
        &format!("runs/{run_id}/outline.jsonl"),
        &outline_output,
    )
    .await;
    put_output(
        &s,
        &output_folder,
        &format!("runs/{run_id}/graph.jsonl"),
        b"",
    )
    .await;
    compute::complete(
        &s.app,
        &target,
        &run_id,
        compute::Report {
            state: "succeeded".into(),
            exit_code: 0,
            stdout: String::new(),
            stderr: String::new(),
            result: String::new(),
            error: String::new(),
        },
    )
    .await
    .unwrap();
    assert!(knowledge::work_once(&s.app, now_ms()).await.unwrap());
    let indexed: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM kb_chunks WHERE kb_id = $1")
        .bind(&kb)
        .fetch_one(s.app.db.pool())
        .await
        .unwrap();
    assert_eq!(indexed, 1);
    let shown = s
        .get(&format!("/api/v1/workspaces/{ws}/knowledge/{kb}"), &ana())
        .await
        .json();
    assert_eq!(
        (
            shown["state"].as_str(),
            shown["chunks"].as_i64(),
            shown["documents"].as_i64()
        ),
        (Some("ready"), Some(1), Some(1))
    );

    s.grant(&ws, &ana(), &kb, "user:bob", "reader").await;
    let hash = "c".repeat(64);
    // Many hidden outline rows, one statement each (a portable `$n` insert: SQLite and PostgreSQL both take it).
    for i in 0..5001_i64 {
        sqlx::query("INSERT INTO kb_outline (kb_id, source_id, path, node_id, parent_id, title, level, text, content_hash) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)")
            .bind(&kb)
            .bind(&source)
            .bind("handbook/policy.md")
            .bind(format!("hidden-{i}"))
            .bind("")
            .bind("Hidden")
            .bind(1_i64)
            .bind("")
            .bind(&hash)
            .execute(s.app.db.pool())
            .await
            .unwrap();
    }
    let search = format!("/api/v1/workspaces/{ws}/knowledge/{kb}/search");
    let hidden = s
        .post(
            &search,
            &bob(),
            json!({"query": "policy", "strategy": "hybrid"}),
        )
        .await;
    assert_eq!(hidden.status, 200, "{}", hidden.text());
    assert_eq!(hidden.json()["items"], json!([]));
    assert_eq!(
        s.get(
            &format!(
                "/api/v1/workspaces/{ws}/knowledge/{kb}/section?path=handbook%2Fpolicy.md&node_id={node_id}"
            ),
            &bob(),
        )
        .await
        .status,
        404
    );
    let hidden_outline = s
        .get(
            &format!("/api/v1/workspaces/{ws}/knowledge/{kb}/outline"),
            &bob(),
        )
        .await;
    assert_eq!(hidden_outline.status, 200, "{}", hidden_outline.text());
    assert_eq!(hidden_outline.json()["items"], json!([]));
    sqlx::query(
        "DELETE FROM kb_outline WHERE kb_id = $1 AND source_id = $2 AND node_id LIKE 'hidden-%'",
    )
    .bind(&kb)
    .bind(&source)
    .execute(s.app.db.pool())
    .await
    .unwrap();

    s.grant(&ws, &ana(), &source, "user:bob", "reader").await;
    let visible = s
        .post(
            &search,
            &bob(),
            json!({"query": "policy", "strategy": "hybrid"}),
        )
        .await;
    assert_eq!(visible.status, 200, "{}", visible.text());
    assert_eq!(visible.json()["items"].as_array().unwrap().len(), 1);
    let section = s
        .get(
            &format!(
                "/api/v1/workspaces/{ws}/knowledge/{kb}/section?path=handbook%2Fpolicy.md&node_id={node_id}"
            ),
            &bob(),
        )
        .await;
    assert_eq!(section.status, 200, "{}", section.text());
    let tree = s
        .post(
            &search,
            &ana(),
            json!({"query": "policy", "strategy": "tree"}),
        )
        .await;
    assert_eq!(tree.status, 200, "{}", tree.text());
    assert_ne!(
        tree.json()["items"][0]["text"],
        visible.json()["items"][0]["text"],
        "tree returns the full section; hybrid returns the matched chunk"
    );
    let outline = s
        .get(
            &format!("/api/v1/workspaces/{ws}/knowledge/{kb}/outline"),
            &bob(),
        )
        .await;
    assert_eq!(outline.status, 200, "{}", outline.text());
    assert_eq!(outline.json()["items"].as_array().unwrap().len(), 1);
}

both!(completed_index_is_searchable_only_through_current_source_grants);

async fn a_knowledge_base_shows_its_state_and_hides_its_sources_from_readers(s: Server) {
    let ws = s.acme().await;
    s.assign(&ws, &[&bob()]).await;
    let catalog = s.make(&ws, &ana(), "catalog", "", "docs").await;
    let schema = s.make(&ws, &ana(), "schema", &catalog, "main").await;
    s.make(&ws, &ana(), "volume", &schema, "handbook").await;
    let kb = make_knowledge_base(&s, &ws, &schema, "docs.main.handbook").await;
    let url = format!("/api/v1/workspaces/{ws}/knowledge/{kb}");

    let mine = s.get(&url, &ana()).await;
    assert_eq!(mine.status, 200, "{}", mine.text());
    let shown = mine.json();
    assert_eq!(shown["state"], "not_indexed");
    assert_eq!(shown["chunks"], 0);
    assert!(shown["last_run"].is_null());
    assert_eq!(
        shown["definition"]["sources"][0]["path"],
        "docs.main.handbook"
    );

    // Someone who may not see it is told it is not there; someone who may read it sees no sources.
    assert_eq!(s.get(&url, &bob()).await.status, 404);
    s.grant(&ws, &ana(), &kb, "user:bob", "reader").await;
    let seen = s.get(&url, &bob()).await;
    assert_eq!(seen.status, 200, "{}", seen.text());
    assert!(seen.json().get("definition").is_none());
}
both!(a_knowledge_base_shows_its_state_and_hides_its_sources_from_readers);
