//! Function definitions are stored inside the same transaction as their catalog object.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::common::{ana, fresh_db, server};
use loamz_data_server::compute::functions::{model::Definition, store};
use serde_json::json;

async fn definitions_are_transactional(postgres: bool) {
    let s = server(fresh_db(postgres).await).await;
    let ws = s.acme().await;
    let cat = s.make(&ws, &ana(), "catalog", "", "tools").await;
    let schema = s.make(&ws, &ana(), "schema", &cat, "main").await;
    let id = s.make(&ws, &ana(), "function", &schema, "example").await;
    let definition: Definition = serde_json::from_value(json!({
        "language":"sql", "description":"", "body":"select :x", "reads":[],
        "parameters":[{"name":"x", "type":"integer", "required":true, "description":""}]
    }))
    .unwrap();
    let mut tx = s.app.db.begin().await.unwrap();
    store::insert(&mut *tx, &id, &definition).await.unwrap();
    tx.rollback().await.unwrap();
    assert!(
        store::get(s.app.db.pool(), &id, "")
            .await
            .unwrap()
            .is_none()
    );
    let mut tx = s.app.db.begin().await.unwrap();
    store::insert(&mut *tx, &id, &definition).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        store::get(s.app.db.pool(), &id, "")
            .await
            .unwrap()
            .unwrap()
            .body,
        "select :x"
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
