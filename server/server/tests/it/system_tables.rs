//! Governed activity tables are real Iceberg snapshots with Parquet data.

#![allow(clippy::unwrap_used)]

use arrow_array::StringArray;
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

async fn completed(s: &Server, ws: &str, secret: &str) -> String {
    let reply = s
        .post(
            &format!("/api/v1/workspaces/{ws}/sql/statements"),
            &ana(),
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

async fn contents(s: &Server, ws: &str) -> (Value, Vec<String>) {
    let (table, _) = catalogs::resolve(
        &s.app,
        ws,
        ACME,
        &["system".into(), "compute".into(), "runs".into()],
    )
    .await
    .unwrap();
    let metadata: Value =
        serde_json::from_slice(&bytes(s, &table.folder, &table.metadata).await).unwrap();
    let location = metadata["location"].as_str().unwrap();
    let snapshot = metadata["snapshots"].as_array().unwrap().last().unwrap();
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
    let mut ids = Vec::new();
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
            let batch = batch.unwrap();
            assert!(batch.schema().field_with_name("sql").is_err());
            let column = batch
                .column(0)
                .as_any()
                .downcast_ref::<StringArray>()
                .unwrap();
            ids.extend(column.iter().map(|id| id.unwrap().to_owned()));
        }
    }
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
    let first = completed(&s, &ws, &token).await;
    let now = now_ms() + 1;
    export(&s, now).await;
    let second = completed(&s, &ws, &token).await;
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
