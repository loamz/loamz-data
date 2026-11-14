//! Function definitions are stored inside the same transaction as their catalog object.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::common::{ana, bob, fresh_db, server, token};
use loamz_data_server::{
    compute::functions::{service, store},
    governance::context::{WsCtx, identity_of},
};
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
    let who = identity_of(&s.app, &token(&bob())).await.unwrap();
    let ctx = WsCtx::open(&s.app, who, &ws).await.unwrap();
    assert!(
        service::prepare(&s.app, &ctx, &id, &json!({"x": 1}))
            .await
            .is_err()
    );
    s.grant(&ws, &ana(), &id, "user:bob", "reader").await;
    let listed = s.get(&url, &bob()).await;
    assert_eq!(listed.status, 200, "{}", listed.text());
    let prepared = service::prepare(&s.app, &ctx, &id, &json!({"x": 123}))
        .await
        .unwrap();
    assert!(prepared.sql.unwrap().contains("123"));
    assert_eq!(prepared.argument_names, ["x"]);
    assert!(
        service::prepare(&s.app, &ctx, &id, &json!({"x": "not an integer"}))
            .await
            .is_err()
    );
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
    let made = s
        .post(
            &format!("/api/v1/workspaces/{ws}/compute/targets"),
            &ana(),
            json!({"name":"function-test", "max_memory_mb":2048, "max_cpu_millis":1000}),
        )
        .await;
    assert_eq!(made.status, 201, "{}", made.text());
    let secret = made.json()["secret"].as_str().unwrap().to_owned();
    loamz_data_server::compute::service::authenticate_agent(&s.app, &secret)
        .await
        .unwrap();
    let owner = identity_of(&s.app, &token(&ana())).await.unwrap();
    let owner_ctx = WsCtx::open(&s.app, owner, &ws).await.unwrap();
    for _ in 0..8 {
        service::submit(&s.app, &owner_ctx, &id, &json!({"x": 987654321}))
            .await
            .unwrap();
    }
    assert!(matches!(
        service::submit(&s.app, &owner_ctx, &id, &json!({"x": 987654321})).await,
        Err(loamz_data_server::kernel::error::Error::TooManyRequests(_))
    ));
    let targets: Vec<String> =
        sqlx::query_scalar("SELECT target FROM audit WHERE action = 'function.call'")
            .fetch_all(s.app.db.pool())
            .await
            .unwrap();
    assert_eq!(targets.len(), 8);
    assert!(
        targets
            .iter()
            .all(|target| target.contains("arguments x") && !target.contains("987654321"))
    );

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
