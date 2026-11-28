//! Knowledge-base indexing is a caller-scoped job; retrieval must recheck source grants.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    clippy::format_collect
)]

use crate::common::{
    self, Server, ana, bob,
    fake_mlflow::{self, KEY},
    fresh_db,
};
use std::{
    collections::hash_map::DefaultHasher,
    hash::{Hash, Hasher},
    sync::{Arc, Mutex},
};

use axum::{Json, Router, extract::State, http::StatusCode, routing::post};
use loamz_data_server::{
    compute::{knowledge::service as knowledge, model::Target, service as compute},
    kernel::now_ms,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

/// The model provider: external to us, so the tests run a small OpenAI-compatible one (embeddings and chat), reached through a fake `MLflow` that
/// passes calls on to it and through the real gateway routes. It remembers what it was asked.
struct Provider {
    /// How many numbers its vectors have.
    dims: usize,
    /// Throttle (429) this many calls, then answer; or answer this status for every call.
    throttle: usize,
    broken: Option<u16>,
    /// The texts of every embeddings call, and the passages of every chat call.
    embedded: Vec<Vec<String>>,
    asked: Vec<String>,
    /// How many chat answers are prose, not JSON, before it answers well.
    prose: usize,
}

type Upstream = Arc<Mutex<Provider>>;

fn vector(text: &str, dims: usize) -> Vec<f32> {
    let mut v = vec![0.0_f32; dims];
    for word in text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
    {
        let mut h = DefaultHasher::new();
        word.to_lowercase().hash(&mut h);
        v[usize::try_from(h.finish() % dims as u64).unwrap()] += 1.0;
    }
    let norm = v.iter().map(|x| x * x).sum::<f32>().sqrt().max(1.0);
    v.into_iter().map(|x| x / norm).collect()
}

async fn embeddings(
    State(p): State<Upstream>,
    Json(body): Json<Value>,
) -> (StatusCode, Json<Value>) {
    let mut p = p.lock().unwrap();
    let texts: Vec<String> = body["input"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t.as_str().unwrap().to_owned())
        .collect();
    p.embedded.push(texts.clone());
    if p.throttle > 0 {
        p.throttle -= 1;
        return (
            StatusCode::TOO_MANY_REQUESTS,
            Json(json!({"error": {"message": "slow down"}})),
        );
    }
    if let Some(status) = p.broken {
        return (
            StatusCode::from_u16(status).unwrap(),
            Json(json!({"error": {"message": "the provider is broken"}})),
        );
    }
    let data: Vec<Value> = texts
        .iter()
        .enumerate()
        .map(|(i, t)| json!({"object": "embedding", "index": i, "embedding": vector(t, p.dims)}))
        .collect();
    (
        StatusCode::OK,
        Json(
            json!({"object": "list", "data": data, "model": body["model"], "usage": {"prompt_tokens": 1, "total_tokens": 1}}),
        ),
    )
}

async fn chat(State(p): State<Upstream>, Json(body): Json<Value>) -> Json<Value> {
    let mut p = p.lock().unwrap();
    let passage = body["messages"][1]["content"].as_str().unwrap().to_owned();
    p.asked.push(passage);
    let answer = if p.prose > 0 {
        p.prose -= 1;
        "I am sorry, I cannot do that.".to_owned()
    } else {
        json!({"entities": [{"name": "Atlas", "type": "Project"}, {"name": "Ana", "type": "Person"}],
               "relations": [{"source": "Ana", "relation": "leads", "target": "Atlas"}]})
        .to_string()
    };
    Json(json!({"choices": [{"message": {"role": "assistant", "content": answer}}]}))
}

/// Everything a test stands on: the provider, the fake `MLflow` in front of it, and the server whose gateway talks to that.
struct World {
    provider: Upstream,
    mlflow: fake_mlflow::Shared,
}

async fn world(postgres: bool) -> (Server, World) {
    let provider: Upstream = Arc::new(Mutex::new(Provider {
        dims: 8,
        throttle: 0,
        broken: None,
        embedded: Vec::new(),
        asked: Vec::new(),
        prose: 0,
    }));
    let router = Router::new()
        .route("/v1/embeddings", post(embeddings))
        .route("/v1/chat/completions", post(chat))
        .with_state(provider.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let (url, mlflow) = fake_mlflow::start().await;
    mlflow.lock().unwrap().upstream = Some(address);
    let server = common::server_with_native_mlflow(fresh_db(postgres).await, url, KEY).await;
    (server, World { provider, mlflow })
}

macro_rules! both {
    ($name:ident) => {
        mod $name {
            use super::*;
            #[tokio::test]
            async fn sqlite() {
                let (s, w) = world(false).await;
                super::$name(s, w).await;
            }
            #[tokio::test]
            #[ignore = "needs LOAMZ_TEST_POSTGRES_URL"]
            async fn postgres() {
                let (s, w) = world(true).await;
                super::$name(s, w).await;
            }
        }
    };
}

/// A provider key, an embedding endpoint called `embed` and a chat endpoint called `extract`, made through the real gateway routes.
async fn endpoints(s: &Server, ws: &str) {
    let base = format!("/api/v1/workspaces/{ws}/gateway");
    let key = s
        .post(
            &format!("{base}/secrets"),
            &ana(),
            json!({"name": "provider", "provider": "openai", "api_key": fake_mlflow::SECRET}),
        )
        .await;
    assert_eq!(key.status, 201, "{}", key.text());
    for (name, kind, model) in [
        ("embed", "embedding", "text-embedding-3-small"),
        ("extract", "chat", "gpt-4o-mini"),
    ] {
        let made = s
            .post(
                &format!("{base}/endpoints"),
                &ana(),
                json!({"name": name, "kind": kind, "models": [{"provider": "openai", "model": model, "secret": "provider"}]}),
            )
            .await;
        assert_eq!(made.status, 201, "{}", made.text());
    }
}

/// Lets a person use the endpoint called `name`.
async fn allow(s: &Server, ws: &str, name: &str, who: &common::Who) {
    let base = format!("/api/v1/workspaces/{ws}/gateway");
    let id = s.get(&format!("{base}/endpoints"), &ana()).await.json()["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["name"] == name)
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let put = s
        .put(
            &format!("{base}/endpoints/{id}/access"),
            &ana(),
            json!({"principals": [{"principal": who.id()}]}),
        )
        .await;
    assert_eq!(put.status, 200, "{}", put.text());
}

fn definition(source: &str) -> Value {
    json!({
        "description": "team policies",
        "sources": [{"kind": "volume", "path": source, "globs": ["**/*.md"]}],
        "strategies": [{"kind": "hybrid", "chunk": {"size": 800, "overlap": 100}}, {"kind": "tree"}],
        "refresh": {"mode": "manual"},
        "embedding": "embed"
    })
}

async fn make_knowledge_base(s: &Server, ws: &str, schema: &str, source: &str) -> String {
    make_knowledge_base_as(s, ws, schema, "policies", definition(source)).await
}

async fn make_knowledge_base_as(
    s: &Server,
    ws: &str,
    schema: &str,
    name: &str,
    definition: Value,
) -> String {
    let response = s
        .post(
            &format!("/api/v1/workspaces/{ws}/securables"),
            &ana(),
            json!({
                "kind": "knowledge_base",
                "parent_id": schema,
                "name": name,
                "definition": definition
            }),
        )
        .await;
    assert_eq!(response.status, 201, "{}", response.text());
    response.json()["id"].as_str().unwrap().to_owned()
}

/// A compute agent that takes the extraction jobs.
async fn agent(s: &Server, ws: &str) -> Target {
    let reply = s
        .post(
            &format!("/api/v1/workspaces/{ws}/compute/targets"),
            &ana(),
            json!({"name": "knowledge-worker", "max_memory_mb": 512, "max_cpu_millis": 1000}),
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.text());
    compute::authenticate_agent(&s.app, reply.json()["secret"].as_str().unwrap())
        .await
        .unwrap()
}

fn sha(text: &str) -> String {
    Sha256::digest(text.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Queues an index run as ana, plays the sandbox job (it writes what `index_job.py` writes: one document per `(path, chunk texts)`, one outline
/// node each), completes the run, and lets the server's worker do its part. Returns the run's id.
async fn index_run(
    s: &Server,
    ws: &str,
    kb: &str,
    source: &str,
    target: &Target,
    documents: &[(&str, Vec<String>)],
    rebuild: bool,
) -> String {
    let queued = s
        .post(
            &format!("/api/v1/workspaces/{ws}/knowledge/{kb}/index"),
            &ana(),
            json!({"rebuild": rebuild}),
        )
        .await;
    assert_eq!(queued.status, 202, "{}", queued.text());
    let run_id = queued.json()["id"].as_str().unwrap().to_owned();
    let lease = compute::lease(&s.app, target).await.unwrap().unwrap();
    assert_eq!(lease.run.id, run_id);
    let output_volume: String =
        sqlx::query_scalar("SELECT output_volume_id FROM kb_index_runs WHERE run_id = $1")
            .bind(&run_id)
            .fetch_one(s.app.db.pool())
            .await
            .unwrap();
    let folder: String = sqlx::query_scalar("SELECT folder FROM securables WHERE id = $1")
        .bind(output_volume)
        .fetch_one(s.app.db.pool())
        .await
        .unwrap();
    let (mut chunks, mut outline) = (Vec::new(), Vec::new());
    for (path, texts) in documents {
        let hash = sha(&texts.join("\n"));
        let node = format!("section-{}", sha(path));
        chunks.push(json!({
            "type": "document", "source_id": source, "source_kind": "volume",
            "path": path, "content_hash": hash
        }));
        for (i, text) in texts.iter().enumerate() {
            chunks.push(json!({
                "type": "chunk", "source_id": source, "source_kind": "volume",
                "path": path, "chunk_id": format!("{path}-{i}"),
                "section": node, "title": "Policy", "text": text,
                "tokens": text.to_lowercase().split_whitespace().collect::<Vec<_>>(),
                "content_hash": hash
            }));
        }
        outline.push(json!({
            "source_id": source, "path": path, "node_id": node,
            "parent_id": "", "title": "Policy", "level": 1, "text": format!("## Policy\n{}", texts.join("\n")),
            "content_hash": hash
        }));
    }
    put_output(
        s,
        &folder,
        &format!("runs/{run_id}/chunks.jsonl"),
        &jsonl(chunks),
    )
    .await;
    put_output(
        s,
        &folder,
        &format!("runs/{run_id}/outline.jsonl"),
        &jsonl(outline),
    )
    .await;
    compute::complete(
        &s.app,
        target,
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
    run_id
}

async fn shown(s: &Server, ws: &str, kb: &str) -> Value {
    s.get(&format!("/api/v1/workspaces/{ws}/knowledge/{kb}"), &ana())
        .await
        .json()
}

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

async fn indexing_is_a_queued_job_with_declared_source_reads(s: Server, _w: World) {
    let ws = s.acme().await;
    endpoints(&s, &ws).await;
    let catalog = s.make(&ws, &ana(), "catalog", "", "docs").await;
    let schema = s.make(&ws, &ana(), "schema", &catalog, "main").await;
    let source = s.make(&ws, &ana(), "volume", &schema, "handbook").await;
    let kb = make_knowledge_base(&s, &ws, &schema, "docs.main.handbook").await;
    agent(&s, &ws).await;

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

async fn definitions_name_real_endpoints_and_reject_paths_that_escape_the_source(
    s: Server,
    _w: World,
) {
    let ws = s.acme().await;
    let catalog = s.make(&ws, &ana(), "catalog", "", "docs").await;
    let schema = s.make(&ws, &ana(), "schema", &catalog, "main").await;
    let post = async |name: &str, definition: Value| {
        s.post(
            &format!("/api/v1/workspaces/{ws}/securables"),
            &ana(),
            json!({"kind": "knowledge_base", "parent_id": schema, "name": name, "definition": definition}),
        )
        .await
    };
    // No endpoint exists yet: a hybrid or graph strategy has nothing to call. A strategy that needs no model does not need the gateway's.
    let none = post("hybrid", definition("docs.main.handbook")).await;
    assert_eq!(none.status, 400, "{}", none.text());
    assert!(none.text().contains("no embedding endpoint called embed"));
    let mut tree = definition("docs.main.handbook");
    tree["strategies"] = json!([{"kind": "tree"}]);
    tree["embedding"] = Value::Null;
    assert_eq!(post("tree", tree.clone()).await.status, 201);

    endpoints(&s, &ws).await;
    let valid = post("safe", definition("docs.main.handbook")).await;
    assert_eq!(valid.status, 201, "{}", valid.text());
    // The wrong kind of endpoint, an unknown one, none named, and one named without a hybrid strategy are all refused.
    let mut wrong = definition("docs.main.handbook");
    wrong["embedding"] = json!("extract");
    assert_eq!(post("wrong", wrong).await.status, 400);
    let mut unnamed = definition("docs.main.handbook");
    unnamed["embedding"] = Value::Null;
    assert_eq!(post("unnamed", unnamed).await.status, 400);
    let mut stray = tree.clone();
    stray["embedding"] = json!("embed");
    assert_eq!(post("stray", stray).await.status, 400);
    let mut fake = definition("docs.main.handbook");
    fake["embedding"] = json!("fake");
    assert_eq!(post("fake", fake).await.status, 400);
    // A graph strategy names a chat endpoint, and the server's old shape (a graph with no model) is no longer a definition.
    let mut graph = tree.clone();
    graph["strategies"] = json!([{"kind": "graph", "extractor": "extract"}]);
    assert_eq!(post("graph", graph.clone()).await.status, 201);
    graph["strategies"] = json!([{"kind": "graph", "extractor": "embed"}]);
    assert_eq!(post("graph-wrong", graph.clone()).await.status, 400);
    graph["strategies"] = json!([{"kind": "graph"}]);
    assert_eq!(post("graph-bare", graph).await.status, 400);

    let response = post("escape", definition("docs.main.handbook/../../private")).await;
    assert_eq!(response.status, 400, "{}", response.text());
    assert!(
        response.json()["detail"]
            .as_str()
            .unwrap_or_default()
            .contains("source")
    );
}

both!(definitions_name_real_endpoints_and_reject_paths_that_escape_the_source);

async fn completed_index_is_searchable_only_through_current_source_grants(s: Server, w: World) {
    let ws = s.acme().await;
    s.assign(&ws, &[&bob()]).await;
    endpoints(&s, &ws).await;
    let catalog = s.make(&ws, &ana(), "catalog", "", "docs").await;
    let schema = s.make(&ws, &ana(), "schema", &catalog, "main").await;
    let source = s.make(&ws, &ana(), "volume", &schema, "handbook").await;
    let kb = make_knowledge_base(&s, &ws, &schema, "docs.main.handbook").await;
    let target = agent(&s, &ws).await;

    let queued = s
        .post(
            &format!("/api/v1/workspaces/{ws}/knowledge/{kb}/index"),
            &ana(),
            json!({}),
        )
        .await;
    assert_eq!(queued.status, 202, "{}", queued.text());
    let shown_now = shown(&s, &ws, &kb).await;
    assert_eq!(shown_now["state"], "indexing");
    assert_eq!(shown_now["last_run"]["state"], "queued");
    // The same run, finished by the sandbox and then by the server.
    let lease = compute::lease(&s.app, &target).await.unwrap().unwrap();
    assert_eq!(lease.run.id, queued.json()["id"].as_str().unwrap());
    compute::complete(
        &s.app,
        &target,
        &lease.run.id,
        compute::Report {
            state: "failed".into(),
            exit_code: 1,
            stdout: String::new(),
            stderr: String::new(),
            result: String::new(),
            error: "no sandbox here".into(),
        },
    )
    .await
    .unwrap();
    assert!(!knowledge::work_once(&s.app, now_ms()).await.unwrap());
    let failed = shown(&s, &ws, &kb).await;
    assert_eq!(failed["state"], "failed", "{failed}");
    assert!(
        failed["last_run"]["error"]
            .as_str()
            .unwrap()
            .contains("did not succeed")
    );

    let text = "Policy applies to staff.";
    index_run(
        &s,
        &ws,
        &kb,
        &source,
        &target,
        &[("handbook/policy.md", vec![text.to_owned()])],
        false,
    )
    .await;
    let node_id = format!("section-{}", sha("handbook/policy.md"));
    let indexed: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM kb_chunks WHERE kb_id = $1")
        .bind(&kb)
        .fetch_one(s.app.db.pool())
        .await
        .unwrap();
    assert_eq!(indexed, 1);
    let (size, model): (i64, String) =
        sqlx::query_as("SELECT vector_size, embedding_model FROM kb_defs WHERE securable_id = $1")
            .bind(&kb)
            .fetch_one(s.app.db.pool())
            .await
            .unwrap();
    assert_eq!((size, model.as_str()), (8, "text-embedding-3-small"));
    {
        let p = w.provider.lock().unwrap();
        assert_eq!(p.embedded, vec![vec![text.to_owned()]]);
        let m = w.mlflow.lock().unwrap();
        assert!(
            m.calls
                .iter()
                .any(|(who, path)| who == "ana" && path == "gateway/embed/mlflow/invocations"),
            "the index is embedded as the person who asked: {:?}",
            m.calls
        );
    }
    let shown_now = shown(&s, &ws, &kb).await;
    assert_eq!(
        (
            shown_now["state"].as_str(),
            shown_now["chunks"].as_i64(),
            shown_now["documents"].as_i64()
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
    let before = w.provider.lock().unwrap().embedded.len();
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
        w.provider.lock().unwrap().embedded.len(),
        before,
        "nothing the caller may read: the model is not asked"
    );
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
    // Bob may read the files, but the search needs the embedding endpoint too: a plain refusal, saying what to ask for and not naming it.
    let refused = s
        .post(
            &search,
            &bob(),
            json!({"query": "policy", "strategy": "hybrid"}),
        )
        .await;
    assert_eq!(refused.status, 404, "{}", refused.text());
    assert!(refused.text().contains("embedding endpoint"));
    assert!(!refused.text().contains("embed\""));
    allow(&s, &ws, "embed", &bob()).await;
    let visible = s
        .post(
            &search,
            &bob(),
            json!({"query": "policy", "strategy": "hybrid"}),
        )
        .await;
    assert_eq!(visible.status, 200, "{}", visible.text());
    assert_eq!(visible.json()["items"].as_array().unwrap().len(), 1);
    assert!(
        w.mlflow
            .lock()
            .unwrap()
            .calls
            .iter()
            .any(|(who, path)| who == "bob" && path == "gateway/embed/mlflow/invocations"),
        "the query is embedded as the person who searches"
    );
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

async fn the_gateways_answers_become_the_runs_result_and_calls_are_batched(s: Server, w: World) {
    let ws = s.acme().await;
    endpoints(&s, &ws).await;
    let catalog = s.make(&ws, &ana(), "catalog", "", "docs").await;
    let schema = s.make(&ws, &ana(), "schema", &catalog, "main").await;
    let source = s.make(&ws, &ana(), "volume", &schema, "handbook").await;
    let kb = make_knowledge_base(&s, &ws, &schema, "docs.main.handbook").await;
    let target = agent(&s, &ws).await;
    let many: Vec<String> = (0..150)
        .map(|i| format!("Rule number {i} says wear boots."))
        .collect();

    // A provider that throttles twice is waited out, and 150 chunks go in calls of at most 64.
    w.provider.lock().unwrap().throttle = 2;
    index_run(
        &s,
        &ws,
        &kb,
        &source,
        &target,
        &[("handbook/rules.md", many.clone())],
        false,
    )
    .await;
    {
        let p = w.provider.lock().unwrap();
        let sizes: Vec<usize> = p.embedded.iter().map(Vec::len).collect();
        assert_eq!(
            sizes,
            vec![64, 64, 64, 64, 22],
            "two throttled tries, then 64 + 64 + 22: {sizes:?}"
        );
    }
    let now = shown(&s, &ws, &kb).await;
    assert_eq!(
        (now["state"].as_str(), now["chunks"].as_i64()),
        (Some("ready"), Some(150)),
        "{now}"
    );

    // A provider that is down: the run fails, and says why where the page shows it. What was indexed stays.
    w.provider.lock().unwrap().broken = Some(500);
    let edited: Vec<String> = vec!["A new rule says wear hats.".to_owned()];
    let run = index_run(
        &s,
        &ws,
        &kb,
        &source,
        &target,
        &[("handbook/rules.md", edited)],
        false,
    )
    .await;
    let now = shown(&s, &ws, &kb).await;
    assert_eq!(now["last_run"]["run_id"], run);
    assert_eq!(now["last_run"]["state"], "failed", "{now}");
    assert!(
        now["last_run"]["error"]
            .as_str()
            .unwrap()
            .contains("provider answered 500"),
        "{now}"
    );
    assert_eq!(now["chunks"], 150);
    assert_eq!(now["state"], "ready");

    // A gateway that no longer has the endpoint: the person is told it is not theirs, whatever the cause.
    w.provider.lock().unwrap().broken = None;
    let base = format!("/api/v1/workspaces/{ws}/gateway");
    let id = s.get(&format!("{base}/endpoints"), &ana()).await.json()["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["name"] == "embed")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(
        s.delete(&format!("{base}/endpoints/{id}"), &ana())
            .await
            .status,
        204
    );
    let gone = s
        .post(
            &format!("/api/v1/workspaces/{ws}/knowledge/{kb}/index"),
            &ana(),
            json!({}),
        )
        .await;
    assert_eq!(gone.status, 400, "{}", gone.text());
    assert!(gone.text().contains("no embedding endpoint called embed"));
}

both!(the_gateways_answers_become_the_runs_result_and_calls_are_batched);

async fn a_model_that_changed_is_noticed_and_a_rebuild_replaces_the_vectors(s: Server, w: World) {
    let ws = s.acme().await;
    endpoints(&s, &ws).await;
    let catalog = s.make(&ws, &ana(), "catalog", "", "docs").await;
    let schema = s.make(&ws, &ana(), "schema", &catalog, "main").await;
    let source = s.make(&ws, &ana(), "volume", &schema, "handbook").await;
    let kb = make_knowledge_base(&s, &ws, &schema, "docs.main.handbook").await;
    let target = agent(&s, &ws).await;
    let docs = [
        (
            "handbook/a.md",
            vec!["Boots are required on site.".to_owned()],
        ),
        (
            "handbook/b.md",
            vec!["Hats are required on site.".to_owned()],
        ),
    ];
    index_run(&s, &ws, &kb, &source, &target, &docs, false).await;
    let search = format!("/api/v1/workspaces/{ws}/knowledge/{kb}/search");
    let found = s
        .post(
            &search,
            &ana(),
            json!({"query": "boots", "strategy": "hybrid"}),
        )
        .await;
    assert_eq!(found.status, 200, "{}", found.text());
    assert_eq!(found.json()["items"][0]["path"], "handbook/a.md");

    // The endpoint's model now makes vectors of another size: searching and a plain re-index both say "re-index", nothing is mixed.
    w.provider.lock().unwrap().dims = 5;
    let stale = s
        .post(
            &search,
            &ana(),
            json!({"query": "boots", "strategy": "hybrid"}),
        )
        .await;
    assert_eq!(stale.status, 409, "{}", stale.text());
    assert!(
        stale.text().contains("index it again with rebuild"),
        "{}",
        stale.text()
    );
    let changed = [
        docs[0].clone(),
        (
            "handbook/b.md",
            vec!["Hats and gloves are required on site.".to_owned()],
        ),
    ];
    let run = index_run(&s, &ws, &kb, &source, &target, &changed, false).await;
    let now = shown(&s, &ws, &kb).await;
    assert_eq!(now["last_run"]["run_id"], run);
    assert_eq!(now["last_run"]["state"], "failed", "{now}");
    assert!(
        now["last_run"]["error"]
            .as_str()
            .unwrap()
            .contains("rebuild"),
        "{now}"
    );

    // A rebuild takes every document again: all the vectors are of the new size, and search works.
    index_run(&s, &ws, &kb, &source, &target, &changed, true).await;
    let (size, long): (i64, i64) = (
        sqlx::query_scalar("SELECT vector_size FROM kb_defs WHERE securable_id = $1")
            .bind(&kb)
            .fetch_one(s.app.db.pool())
            .await
            .unwrap(),
        sqlx::query_scalar(
            "SELECT COUNT(*) FROM kb_chunks WHERE kb_id = $1 AND LENGTH(embedding) <> 20",
        )
        .bind(&kb)
        .fetch_one(s.app.db.pool())
        .await
        .unwrap(),
    );
    assert_eq!((size, long), (5, 0));
    let again = s
        .post(
            &search,
            &ana(),
            json!({"query": "gloves", "strategy": "hybrid"}),
        )
        .await;
    assert_eq!(again.status, 200, "{}", again.text());
    assert_eq!(again.json()["items"][0]["path"], "handbook/b.md");
}

both!(a_model_that_changed_is_noticed_and_a_rebuild_replaces_the_vectors);

async fn a_graph_is_read_out_of_each_chunk_by_a_chat_endpoint(s: Server, w: World) {
    let ws = s.acme().await;
    endpoints(&s, &ws).await;
    let catalog = s.make(&ws, &ana(), "catalog", "", "docs").await;
    let schema = s.make(&ws, &ana(), "schema", &catalog, "main").await;
    let source = s.make(&ws, &ana(), "volume", &schema, "handbook").await;
    let mut def = definition("docs.main.handbook");
    def["embedding"] = Value::Null;
    def["strategies"] = json!([{"kind": "graph", "extractor": "extract"}]);
    let kb = make_knowledge_base_as(&s, &ws, &schema, "graph", def).await;
    let target = agent(&s, &ws).await;
    let docs = [(
        "handbook/plan.md",
        vec!["Ana leads the Atlas project.".to_owned()],
    )];

    // An answer in prose is asked about once more; a second one is the run's failure, said plainly.
    w.provider.lock().unwrap().prose = 2;
    index_run(&s, &ws, &kb, &source, &target, &docs, false).await;
    let now = shown(&s, &ws, &kb).await;
    assert_eq!(now["last_run"]["state"], "failed", "{now}");
    assert!(
        now["last_run"]["error"]
            .as_str()
            .unwrap()
            .contains("did not answer the JSON"),
        "{now}"
    );
    w.provider.lock().unwrap().prose = 1;
    index_run(&s, &ws, &kb, &source, &target, &docs, false).await;
    let now = shown(&s, &ws, &kb).await;
    assert_eq!(now["state"], "ready", "{now}");
    {
        let p = w.provider.lock().unwrap();
        assert!(p.embedded.is_empty(), "a graph alone makes no vectors");
        assert_eq!(p.asked.last().unwrap(), "Ana leads the Atlas project.");
    }
    let (nodes, edges): (i64, i64) = (
        sqlx::query_scalar("SELECT COUNT(*) FROM kb_graph_nodes WHERE kb_id = $1")
            .bind(&kb)
            .fetch_one(s.app.db.pool())
            .await
            .unwrap(),
        sqlx::query_scalar(
            "SELECT COUNT(*) FROM kb_graph_edges WHERE kb_id = $1 AND rel = 'leads'",
        )
        .bind(&kb)
        .fetch_one(s.app.db.pool())
        .await
        .unwrap(),
    );
    assert_eq!((nodes, edges), (2, 1));
    assert!(
        w.mlflow
            .lock()
            .unwrap()
            .calls
            .iter()
            .any(|(who, path)| who == "ana" && path == "gateway/mlflow/v1/chat/completions"),
        "the graph is read out as the person who asked"
    );
    let found = s
        .post(
            &format!("/api/v1/workspaces/{ws}/knowledge/{kb}/search"),
            &ana(),
            json!({"query": "atlas", "strategy": "graph"}),
        )
        .await;
    assert_eq!(found.status, 200, "{}", found.text());
    assert_eq!(found.json()["items"][0]["path"], "handbook/plan.md");
}

both!(a_graph_is_read_out_of_each_chunk_by_a_chat_endpoint);

async fn a_knowledge_base_shows_its_state_and_hides_its_sources_from_readers(s: Server, _w: World) {
    let ws = s.acme().await;
    s.assign(&ws, &[&bob()]).await;
    endpoints(&s, &ws).await;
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
    assert_eq!(shown["definition"]["embedding"], "embed");

    // Someone who may not see it is told it is not there; someone who may read it sees no sources.
    assert_eq!(s.get(&url, &bob()).await.status, 404);
    s.grant(&ws, &ana(), &kb, "user:bob", "reader").await;
    let seen = s.get(&url, &bob()).await;
    assert_eq!(seen.status, 200, "{}", seen.text());
    assert!(seen.json().get("definition").is_none());
}
both!(a_knowledge_base_shows_its_state_and_hides_its_sources_from_readers);
