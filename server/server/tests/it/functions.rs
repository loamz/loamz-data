//! Function definitions are stored inside the same transaction as their catalog object.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::too_many_lines)]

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
    let invalid = s.post(&format!("/api/v1/workspaces/{ws}/securables"), &ana(), json!({"kind":"function", "parent_id":schema, "name":"invalid", "definition":{"language":"sql", "description":"", "parameters":[], "body":"select 1", "reads":["tools.main.secret"]}})).await;
    assert_eq!(invalid.status, 400, "{}", invalid.text());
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
    let org: String = sqlx::query_scalar("SELECT org_id FROM securables WHERE id = $1")
        .bind(&id)
        .fetch_one(s.app.db.pool())
        .await
        .unwrap();
    sqlx::query("INSERT INTO grants (org_id, principal, securable, privilege, granted_by, created_ms) VALUES ($1, 'user:bob', $2, 'BROWSE', 'ana', 0)").bind(&org).bind(&id).execute(s.app.db.pool()).await.unwrap();
    assert_eq!(
        s.get(&format!("/api/v1/workspaces/{ws}/securables/{id}"), &bob())
            .await
            .status,
        200
    );
    assert_eq!(s.get(&url, &bob()).await.json()["items"], json!([]));
    assert!(
        service::prepare(&s.app, &ctx, &id, &json!({"x":1}))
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
    let _private_table = s.make(&ws, &ana(), "table", &schema, "private_data").await;
    let restricted = s.post(&format!("/api/v1/workspaces/{ws}/securables"), &ana(), json!({
        "kind":"function", "parent_id":schema, "name":"restricted", "definition": {
            "language":"sql", "description":"", "body":"select * from tools.main.private_data", "reads":[], "parameters":[]
        }
    })).await;
    assert_eq!(restricted.status, 201, "{}", restricted.text());
    let restricted_id = restricted.json()["id"].as_str().unwrap().to_owned();
    s.grant(&ws, &ana(), &restricted_id, "user:bob", "reader")
        .await;
    let entitlement = s
        .put(
            &format!("/api/v1/workspaces/{ws}/entitlements"),
            &ana(),
            json!({"principal":"user:bob", "entitlement":"sql-access"}),
        )
        .await;
    assert_eq!(entitlement.status, 204, "{}", entitlement.text());
    let denied = service::submit(&s.app, &ctx, &restricted_id, &json!({})).await;
    assert!(
        matches!(
            denied,
            Err(loamz_data_server::kernel::error::Error::NotFound(_))
        ),
        "the function owner's table access must not be used"
    );
    let transfer = s
        .put(
            &format!("/api/v1/workspaces/{ws}/securables/{restricted_id}/owner"),
            &ana(),
            json!({"owner":"user:bob"}),
        )
        .await;
    assert_eq!(transfer.status, 204, "{}", transfer.text());
    assert!(
        matches!(
            service::submit(&s.app, &ctx, &restricted_id, &json!({})).await,
            Err(loamz_data_server::kernel::error::Error::NotFound(_))
        ),
        "ownership cannot grant data access"
    );
    let made = s
        .post(
            &format!("/api/v1/workspaces/{ws}/compute/targets"),
            &ana(),
            json!({"name":"function-test", "max_memory_mb":2048, "max_cpu_millis":1000}),
        )
        .await;
    assert_eq!(made.status, 201, "{}", made.text());
    let secret = made.json()["secret"].as_str().unwrap().to_owned();
    let target = loamz_data_server::compute::service::authenticate_agent(&s.app, &secret)
        .await
        .unwrap();
    let owner = identity_of(&s.app, &token(&ana())).await.unwrap();
    let owner_ctx = WsCtx::open(&s.app, owner, &ws).await.unwrap();
    let python = s.post(&format!("/api/v1/workspaces/{ws}/securables"), &ana(), json!({"kind":"function", "parent_id":schema, "name":"large_output", "definition":{"language":"python", "description":"", "parameters":[], "body":"print('large')", "reads":[]}})).await;
    assert_eq!(python.status, 201, "{}", python.text());
    let python_id = python.json()["id"].as_str().unwrap().to_owned();
    let python_run = service::submit(&s.app, &owner_ctx, &python_id, &json!({}))
        .await
        .unwrap();
    let lease = loamz_data_server::compute::service::lease(&s.app, &target)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(lease.run.id, python_run.id);
    let too_large = loamz_data_server::compute::service::Report {
        state: "succeeded".into(),
        exit_code: 0,
        stdout: String::new(),
        stderr: String::new(),
        result: "x".repeat((4 << 20) + 1),
        error: String::new(),
    };
    assert!(
        loamz_data_server::compute::service::complete(&s.app, &target, &python_run.id, too_large)
            .await
            .is_err()
    );
    let failed = loamz_data_server::compute::service::Report {
        state: "failed".into(),
        exit_code: 1,
        stdout: String::new(),
        stderr: String::new(),
        result: String::new(),
        error: "too large".into(),
    };
    loamz_data_server::compute::service::complete(&s.app, &target, &python_run.id, failed)
        .await
        .unwrap();
    let injection = s.post(&format!("/api/v1/workspaces/{ws}/securables"), &ana(), json!({"kind":"function", "parent_id":schema, "name":"quoted", "definition":{"language":"sql", "description":"", "parameters":[{"name":"text", "type":"string", "required":true, "description":""}], "body":"select :text", "reads":[]}})).await;
    assert_eq!(injection.status, 201, "{}", injection.text());
    let quoted_id = injection.json()["id"].as_str().unwrap().to_owned();
    s.grant(&ws, &ana(), &quoted_id, "user:bob", "reader").await;
    let quoted = service::submit(
        &s.app,
        &ctx,
        &quoted_id,
        &json!({"text":"x'; DROP TABLE tools.main.private_data; --"}),
    )
    .await
    .unwrap();
    let spec: serde_json::Value = serde_json::from_str(&quoted.spec).unwrap();
    let sql = spec["sql"].as_str().unwrap();
    assert!(sql.contains("x''; DROP TABLE"));
    assert!(loamz_data_server::compute::sql::analyze(sql).is_ok());
    let call_url = format!("/api/v1/workspaces/{ws}/functions/{id}/call");
    let call = s
        .post(
            &call_url,
            &ana(),
            json!({"arguments":{"x":987_654_321}, "wait_s":0}),
        )
        .await;
    assert_eq!(call.status, 202, "{}", call.text());
    let args = json!({"x": 987_654_321});
    let attempts = (0..8).map(|_| service::submit(&s.app, &owner_ctx, &id, &args));
    let outcomes = futures_util::future::join_all(attempts).await;
    assert_eq!(outcomes.iter().filter(|result| result.is_ok()).count(), 7);
    assert_eq!(
        outcomes
            .iter()
            .filter(|result| matches!(
                result,
                Err(loamz_data_server::kernel::error::Error::TooManyRequests(_))
            ))
            .count(),
        1
    );
    let targets: Vec<String> = sqlx::query_scalar(
        "SELECT target FROM audit WHERE action = 'function.call' AND target LIKE $1",
    )
    .bind(format!("function {id} %"))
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
