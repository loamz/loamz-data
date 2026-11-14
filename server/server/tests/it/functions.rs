//! Function definitions are stored inside the same transaction as their catalog object.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::common::{ana, bob, fresh_db, server};
use loamz_data_server::compute::functions::store;
use serde_json::json;

async fn definitions_are_transactional(postgres: bool) {
    let s = server(fresh_db(postgres).await).await;
    let ws = s.acme().await;
    s.assign(&ws, &[&bob()]).await;
    let cat = s.make(&ws, &ana(), "catalog", "", "tools").await;
    let schema = s.make(&ws, &ana(), "schema", &cat, "main").await;
    let response = s
        .post(
            &format!("/api/v1/workspaces/{ws}/securables"),
            &ana(),
            json!({
                "kind":"function", "parent_id":schema, "name":"example", "definition": {
                    "language":"sql", "description":"example", "body":"select :x", "reads":[],
                    "parameters":[{"name":"x", "type":"integer", "required":true, "description":""}]
                }
            }),
        )
        .await;
    assert_eq!(response.status, 201, "{}", response.text());
    let id = response.json()["id"].as_str().unwrap().to_owned();
    let url = format!("/api/v1/workspaces/{ws}/functions");
    assert_eq!(s.get(&url, &bob()).await.json()["items"], json!([]));
    s.grant(&ws, &ana(), &id, "user:bob", "reader").await;
    let listed = s.get(&url, &bob()).await;
    assert_eq!(listed.status, 200, "{}", listed.text());
    assert_eq!(listed.json()["items"][0]["name"], "tools.main.example");
    assert_eq!(
        listed.json()["items"][0]["input_schema"]["properties"]["x"]["type"],
        "integer"
    );
    let definition = store::get(s.app.db.pool(), &id, "example")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(definition.body, "select :x");
    let mut tx = s.app.db.begin().await.unwrap();
    sqlx::query("DELETE FROM function_defs WHERE securable_id = $1")
        .bind(&id)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.rollback().await.unwrap();
    assert!(
        store::get(s.app.db.pool(), &id, "example")
            .await
            .unwrap()
            .is_some()
    );
}

#[tokio::test]
async fn sqlite() {
    definitions_are_transactional(false).await;
}

#[tokio::test]
#[ignore = "needs LOAMZ_TEST_POSTGRES_URL"]
async fn postgres() {
    definitions_are_transactional(true).await;
}
