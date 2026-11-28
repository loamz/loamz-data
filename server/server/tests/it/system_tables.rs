//! Governed activity tables are real Iceberg snapshots with Parquet data.

#![allow(clippy::unwrap_used)]

use arrow_array::{Int64Array, RecordBatch, StringArray};
use axum::body::{Body, Bytes};
use futures_util::TryStreamExt as _;
use loamz_data_server::{
    governance::{
        catalogs::service as catalogs,
        lifecycle::{service as lifecycle, system_tables},
    },
    kernel::now_ms,
    storage::tables::manifests,
};
use parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder;
use serde_json::{Value, json};

use crate::common::{ACME, Server, ana, bob, fresh_db, server};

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

async fn agent(s: &Server, ws: &str) -> String {
    let r = s
        .post(
            &format!("/api/v1/workspaces/{ws}/compute/targets"),
            &ana(),
            json!({
                "name":"reporting", "max_memory_mb":2048, "max_cpu_millis":1000
            }),
        )
        .await;
    assert_eq!(r.status, 201, "{}", r.text());
    let secret = r.json()["secret"].as_str().unwrap().to_owned();
    loamz_data_server::compute::service::authenticate_agent(&s.app, &secret)
        .await
        .unwrap();
    secret
}

async fn completed(s: &Server, ws: &str, secret: &str, who: &crate::common::Who) -> String {
    let reply = s
        .post(
            &format!("/api/v1/workspaces/{ws}/sql/statements"),
            who,
            json!({"sql":"SELECT 'private marker'", "wait_s":0}),
        )
        .await;
    assert_eq!(reply.status, 202, "{}", reply.text());
    let id = reply.json()["id"].as_str().unwrap().to_owned();
    let leased = s
        .send(
            "POST",
            "/api/v1/agent/lease?wait_s=0",
            Some(secret),
            Body::empty(),
        )
        .await;
    assert_eq!(leased.status, 200, "{}", leased.text());
    assert_eq!(leased.json()["run"]["id"], id);
    let done = s
        .send(
            "POST",
            &format!("/api/v1/agent/runs/{id}/complete"),
            Some(secret),
            Body::from(json!({"state":"succeeded","exit_code":0,"result":"{}"}).to_string()),
        )
        .await;
    assert_eq!(done.status, 204, "{}", done.text());
    id
}

async fn export(s: &Server, now: i64) {
    assert!(system_tables::enqueue(&s.app, now).await.unwrap());
    assert!(lifecycle::run_once(&s.app, now).await.unwrap());
    let failures: Vec<String> = sqlx::query_scalar(
        "SELECT last_error FROM tasks WHERE kind = 'system.export' AND state <> 'done'",
    )
    .fetch_all(s.app.db.pool())
    .await
    .unwrap();
    if !failures.is_empty() {
        let id: String = sqlx::query_scalar(
            "SELECT id FROM tasks WHERE kind = 'system.export' AND state <> 'done'",
        )
        .fetch_one(s.app.db.pool())
        .await
        .unwrap();
        let identity = loamz_data_server::governance::context::identity_of(
            &s.app,
            &crate::common::token(&ana()),
        )
        .await
        .unwrap();
        let task = lifecycle::task(&s.app, &identity, ACME, &id).await.unwrap();
        let retry = system_tables::export(&s.app, &task, now).await;
        panic!("{failures:?}, direct retry: {retry:?}");
    }
}

async fn bytes(s: &Server, folder: &str, key: &str) -> Bytes {
    let (stream, _) = s.app.places.open(folder, key).await.unwrap();
    let chunks = stream.try_collect::<Vec<_>>().await.unwrap();
    Bytes::from(chunks.concat())
}

async fn exported_rows(
    s: &Server,
    ws: &str,
    schema: &str,
    name: &str,
) -> (Value, Vec<RecordBatch>) {
    let (table, _) = catalogs::resolve(
        &s.app,
        ws,
        ACME,
        &["system".into(), schema.into(), name.into()],
    )
    .await
    .unwrap();
    let metadata: Value =
        serde_json::from_slice(&bytes(s, &table.folder, &table.metadata).await).unwrap();
    let location = metadata["location"].as_str().unwrap();
    let Some(snapshot) = metadata["snapshots"].as_array().unwrap().last() else {
        return (metadata, vec![]);
    };
    let key = |uri: &str| {
        uri.strip_prefix(location)
            .unwrap()
            .strip_prefix('/')
            .unwrap()
            .to_owned()
    };
    let list = bytes(
        s,
        &table.folder,
        &key(snapshot["manifest-list"].as_str().unwrap()),
    )
    .await;
    let paths = manifests::manifest_paths(&list).unwrap();
    let mut batches = Vec::new();
    for path in paths {
        let data = bytes(s, &table.folder, &key(&path)).await;
        let values = apache_avro::Reader::new(data.as_ref())
            .unwrap()
            .next()
            .unwrap()
            .unwrap();
        let apache_avro::types::Value::Record(fields) = values else {
            panic!("expected manifest entry")
        };
        let apache_avro::types::Value::Record(file) = &fields[4].1 else {
            panic!("expected data file")
        };
        let apache_avro::types::Value::String(path) = &file[1].1 else {
            panic!("expected data path")
        };
        let parquet = bytes(s, &table.folder, &key(path)).await;
        for batch in ParquetRecordBatchReaderBuilder::try_new(parquet)
            .unwrap()
            .build()
            .unwrap()
        {
            batches.push(batch.unwrap());
        }
    }
    (metadata, batches)
}

fn text_column(batch: &RecordBatch, name: &str) -> Vec<String> {
    batch
        .column(batch.schema().index_of(name).unwrap())
        .as_any()
        .downcast_ref::<StringArray>()
        .unwrap()
        .iter()
        .map(|value| value.unwrap().to_owned())
        .collect()
}

async fn contents(s: &Server, ws: &str) -> (Value, Vec<String>) {
    let (metadata, batches) = exported_rows(s, ws, "compute", "runs").await;
    let ids = batches
        .iter()
        .flat_map(|batch| {
            assert!(batch.schema().field_with_name("sql").is_err());
            text_column(batch, "id")
        })
        .collect();
    (metadata, ids)
}

async fn runs_are_exported_once_and_governed(s: Server) {
    let ws = s.acme().await;
    s.assign(&ws, &[&bob()]).await;
    let root = format!("/api/v1/workspaces/{ws}");
    let system = format!("{root}/securables/system-{ws}");
    assert_eq!(
        s.get(&system, &ana()).await.json()["owner"],
        format!("system:{ws}")
    );
    assert_eq!(s.get(&system, &bob()).await.status, 404);
    assert_eq!(s.delete(&system, &ana()).await.status, 409);
    let denied = s
        .post(
            &format!("{root}/securables"),
            &ana(),
            json!({
                "kind":"schema","parent_id":format!("system-{ws}"),"name":"invented"
            }),
        )
        .await;
    assert_eq!(denied.status, 403, "{}", denied.text());

    let token = agent(&s, &ws).await;
    let first = completed(&s, &ws, &token, &ana()).await;
    let now = now_ms() + 1;
    export(&s, now).await;
    let second = completed(&s, &ws, &token, &ana()).await;
    export(&s, now + 180_001).await;
    let (meta, ids) = contents(&s, &ws).await;
    assert_eq!(ids, [first, second]);
    assert_eq!(meta["snapshots"].as_array().unwrap().len(), 2);
    export(&s, now + 360_002).await;
    assert_eq!(contents(&s, &ws).await.0, meta);

    let listing = s.get(&format!("{root}/runs"), &ana()).await.json();
    assert_eq!(listing["items"].as_array().unwrap().len(), ids.len());
    assert_eq!(
        s.put(
            &format!("{root}/members"),
            &ana(),
            json!({"principal":"user:bob","role":"admin"})
        )
        .await
        .status,
        204
    );
    let sql = s
        .post(
            &format!("{root}/sql/statements"),
            &bob(),
            json!({"sql":"SELECT count(*) FROM system.compute.runs","wait_s":0}),
        )
        .await;
    assert_eq!(sql.status, 202, "{}", sql.text());
}
both!(runs_are_exported_once_and_governed);

async fn serving(s: &Server, ws: &str, schema: &str) -> String {
    let response = s
        .post(
            &format!("/api/v1/workspaces/{ws}/securables"),
            &ana(),
            json!({
                "kind":"endpoint", "parent_id":schema, "name":"predictions",
                "definition":{"model":"private.main.model","alias":"champion"}
            }),
        )
        .await;
    assert_eq!(response.status, 201, "{}", response.text());
    response.json()["id"].as_str().unwrap().to_owned()
}

#[allow(clippy::too_many_lines)]
async fn usage_lineage_and_audit_stay_in_their_workspace(s: Server) {
    use loamz_data_server::governance::audit::{model::Who, service as audit};

    let ws = s.acme().await;
    let other = s.workspace(&ana(), ACME, "Other").await;
    let cat = s.make(&ws, &ana(), "catalog", "", "shop").await;
    let schema = s.make(&ws, &ana(), "schema", &cat, "main").await;
    let src = s.make(&ws, &ana(), "volume", &schema, "source").await;
    let dst = s.make(&ws, &ana(), "table", &schema, "result").await;
    let endpoint = serving(&s, &ws, &schema).await;
    let clock = now_ms() + 1;

    for (workspace, name) in [(&ws, "ours"), (&other, "theirs")] {
        sqlx::query("INSERT INTO gateway_calls (workspace_id, trace_id, person, endpoint_id, endpoint, at_ms, input_tokens, output_tokens, cost_microusd, latency_ms, status)
            VALUES ($1, 'same-trace-id', 'person-a', 'model-id', $2, $3, 10, 20, 30, 40, 'ok')")
            .bind(workspace).bind(name).bind(clock).execute(s.app.db.pool()).await.unwrap();
    }
    sqlx::query("INSERT INTO serving_calls (id, endpoint_id, person, at_ms, deadline_ms, latency_ms, status, request_bytes, response_bytes)
        VALUES ('call-a', $1, 'person-b', $2, $2, 123, 200, 7, 13)")
        .bind(&endpoint).bind(clock).execute(s.app.db.pool()).await.unwrap();
    sqlx::query("INSERT INTO lineage_edges (id, workspace_id, src_kind, src_id, dst_kind, dst_id, via_kind, via_id, run_id, at_ms)
        VALUES ('local-edge', $1, 'volume', $2, 'table', $3, 'import', '', '', $4),
               ('wrong-workspace-edge', $5, 'volume', $2, 'table', $3, 'import', '', '', $4)")
        .bind(&ws).bind(&src).bind(&dst).bind(clock).bind(&other).execute(s.app.db.pool()).await.unwrap();
    audit::record(
        &s.app,
        ACME,
        &Who::system(""),
        "org.manage",
        &format!("workspace {ws}"),
        "ok",
    )
    .await
    .unwrap();
    audit::record(
        &s.app,
        ACME,
        &Who::system(""),
        "table.commit",
        &format!("table {dst} extra detail"),
        "ok",
    )
    .await
    .unwrap();

    export(&s, clock).await;
    export(&s, clock).await;
    let (_, gateway) = exported_rows(&s, &ws, "ai", "gateway_calls").await;
    assert_eq!(text_column(&gateway[0], "endpoint"), ["ours"]);
    let (_, gateway) = exported_rows(&s, &other, "ai", "gateway_calls").await;
    assert_eq!(text_column(&gateway[0], "endpoint"), ["theirs"]);
    let (_, serving) = exported_rows(&s, &ws, "ai", "serving_calls").await;
    assert_eq!(text_column(&serving[0], "person"), ["person-b"]);
    let bytes = serving[0]
        .column_by_name("bytes")
        .unwrap()
        .as_any()
        .downcast_ref::<Int64Array>()
        .unwrap();
    assert_eq!(bytes.value(0), 20);
    assert!(
        exported_rows(&s, &other, "ai", "serving_calls")
            .await
            .1
            .is_empty()
    );
    let (_, lineage) = exported_rows(&s, &ws, "access", "lineage").await;
    assert_eq!(text_column(&lineage[0], "source"), ["shop.main.source"]);
    assert_eq!(text_column(&lineage[0], "target"), ["shop.main.result"]);
    assert!(
        exported_rows(&s, &other, "access", "lineage")
            .await
            .1
            .is_empty()
    );
    let (_, events) = exported_rows(&s, &ws, "access", "audit").await;
    assert_eq!(
        text_column(&events[0], "action"),
        ["workspace.create", "create.table"]
    );
    assert_eq!(
        text_column(&events[0], "target"),
        [format!("workspace {ws}"), format!("table {dst}")]
    );
    assert!(events[0].schema().field_with_name("hash").is_err());
    let (_, events) = exported_rows(&s, &other, "access", "audit").await;
    assert_eq!(
        text_column(&events[0], "target"),
        [format!("workspace {other}")]
    );
}
both!(usage_lineage_and_audit_stay_in_their_workspace);

async fn gateway_event(s: &Server, ws: &str, id: &str, person: &str) {
    sqlx::query(
        "INSERT INTO gateway_calls (workspace_id, trace_id, person, endpoint_id, endpoint, at_ms,
          input_tokens, output_tokens, cost_microusd, latency_ms, status)
         VALUES ($1, $2, $3, 'endpoint', 'reporting', 100, 10, 20, 30, 40, 'ok')",
    )
    .bind(ws)
    .bind(id)
    .bind(person)
    .execute(s.app.db.pool())
    .await
    .unwrap();
}

async fn erase_removes_old_snapshots_and_prevents_reexport(s: Server) {
    let ws = s.acme().await;
    let root = format!("/api/v1/workspaces/{ws}");
    s.assign(&ws, &[&bob()]).await;
    let entitlement = s
        .put(
            &format!("{root}/entitlements"),
            &ana(),
            json!({"principal":"user:bob","entitlement":"sql-access"}),
        )
        .await;
    assert_eq!(entitlement.status, 204);
    let token = agent(&s, &ws).await;
    let retained = completed(&s, &ws, &token, &ana()).await;
    let removed = completed(&s, &ws, &token, &bob()).await;
    gateway_event(&s, &ws, "first", "bob").await;
    gateway_event(&s, &ws, "second", "ana").await;
    let clock = now_ms() + 1;
    export(&s, clock).await;
    assert!(contents(&s, &ws).await.1.contains(&removed));

    let (runs, _) = catalogs::resolve(
        &s.app,
        &ws,
        ACME,
        &["system".into(), "compute".into(), "runs".into()],
    )
    .await
    .unwrap();
    let old = s.app.places.list(&runs.folder).await.unwrap();
    assert!(old.iter().any(|entry| entry.path.ends_with(".parquet")));
    let task = s
        .post(
            &format!("/api/v1/orgs/{ACME}/erase"),
            &ana(),
            json!({"subject":"user:bob"}),
        )
        .await;
    assert_eq!(task.status, 202, "{}", task.text());
    assert!(lifecycle::run_once(&s.app, clock + 1).await.unwrap());
    let state: String = sqlx::query_scalar("SELECT state FROM tasks WHERE id = $1")
        .bind(task.json()["task_id"].as_str().unwrap())
        .fetch_one(s.app.db.pool())
        .await
        .unwrap();
    assert_eq!(state, "done");
    for entry in old {
        assert!(
            s.app.places.open(&runs.folder, &entry.path).await.is_err(),
            "still present: {}",
            entry.path
        );
    }
    assert!(contents(&s, &ws).await.1.is_empty());

    // A late trace rollup cannot bring a forgotten person's data back.
    gateway_event(&s, &ws, "late", "bob").await;
    export(&s, clock + 2).await;
    assert_eq!(contents(&s, &ws).await.1, [retained]);
    let (_, calls) = exported_rows(&s, &ws, "ai", "gateway_calls").await;
    assert_eq!(text_column(&calls[0], "person"), ["ana"]);
    let (_, events) = exported_rows(&s, &ws, "access", "audit").await;
    assert!(
        !text_column(&events[0], "actor")
            .iter()
            .any(|actor| actor == "bob")
    );
}
both!(erase_removes_old_snapshots_and_prevents_reexport);
