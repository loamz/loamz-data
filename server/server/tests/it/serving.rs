//! Serving endpoint catalog and compute behaviour on both databases.

#![allow(clippy::unwrap_used)]

use crate::common::{Server, ana, bob, fresh_db, server};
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

fn definition() -> Value {
    json!({"model": "ml.models.score", "alias": "champion"})
}

async fn schema(s: &Server, ws: &str) -> String {
    let catalog = s.make(ws, &ana(), "catalog", "", "ml").await;
    s.make(ws, &ana(), "schema", &catalog, "models").await
}

async fn endpoint_catalog_lifecycle(s: Server) {
    let ws = s.acme().await;
    s.assign(&ws, &[&bob()]).await;
    let schema = schema(&s, &ws).await;
    let securables = format!("/api/v1/workspaces/{ws}/securables");
    let draft = |definition| json!({"kind": "endpoint", "parent_id": schema, "name": "predictions", "definition": definition});

    for invalid in [
        Value::Null,
        json!({"model": "ml.models.score"}),
        json!({"model": "ml.models.score", "version": "1", "alias": "champion"}),
        json!({"model": "https://example.test", "alias": "champion"}),
        json!({"model": "ml.models.score", "version": "-1"}),
        json!({"model": "ml.models.score", "alias": "champion", "min_instances": 2}),
        json!({"model": "ml.models.score", "alias": "champion", "env": {"PYTHONPATH": "value"}}),
    ] {
        let reply = s.post(&securables, &ana(), draft(invalid)).await;
        assert_eq!(reply.status, 400, "{}", reply.text());
    }
    assert_eq!(
        s.post(&securables, &bob(), draft(definition()))
            .await
            .status,
        404
    );
    let made = s.post(&securables, &ana(), draft(definition())).await;
    assert_eq!(made.status, 201, "{}", made.text());
    let made = made.json();
    let id = made["id"].as_str().unwrap();
    let endpoint = format!("/api/v1/workspaces/{ws}/serving/{id}");
    let initial = s.get(&endpoint, &ana()).await;
    assert_eq!(initial.status, 200, "{}", initial.text());
    assert_eq!(initial.json()["definition"]["memory_mb"], 1024);
    assert_eq!(s.get(&endpoint, &bob()).await.status, 404);

    s.grant(&ws, &ana(), &schema, "user:bob", "reader").await;
    let replacement = json!({"model": "ml.models.score", "version": "2", "cpu_millis": 1500});
    assert_eq!(s.get(&endpoint, &bob()).await.status, 200);
    assert_eq!(
        s.put(&endpoint, &bob(), replacement.clone()).await.status,
        404
    );
    assert_eq!(s.put(&endpoint, &ana(), replacement).await.status, 204);
    assert_eq!(
        s.get(&endpoint, &ana()).await.json()["definition"]["version"],
        "2"
    );

    assert_eq!(
        s.delete(&format!("{securables}/{id}"), &ana()).await.status,
        202
    );
    assert_eq!(s.get(&endpoint, &ana()).await.status, 404);
}
both!(endpoint_catalog_lifecycle);

async fn create_model(s: &Server, ws: &str, schema_id: String) -> String {
    use loamz_data_server::governance::{
        catalogs::{
            model::{Draft, Kind},
            service as catalogs,
        },
        context::{WsCtx, identity_of},
    };
    let identity = identity_of(&s.app, &crate::common::token(&ana()))
        .await
        .unwrap();
    let ctx = WsCtx::open(&s.app, identity, ws).await.unwrap();
    catalogs::create(
        &s.app,
        &ctx.identity,
        ws,
        ctx.org(),
        &ctx.sides,
        Draft {
            kind: Kind::Model,
            parent_id: schema_id,
            name: "score".into(),
            classification: String::new(),
            placement: String::new(),
            consistency: String::new(),
            location: None,
            table: None,
        },
    )
    .await
    .unwrap()
    .id
}

async fn online_agent(s: &Server, ws: &str, name: &str) -> String {
    let target = s
        .post(
            &format!("/api/v1/workspaces/{ws}/compute/targets"),
            &ana(),
            json!({"name": name, "max_memory_mb": 1024, "max_cpu_millis": 1000}),
        )
        .await;
    assert_eq!(target.status, 201, "{}", target.text());
    let secret = target.json()["secret"].as_str().unwrap().to_owned();
    loamz_data_server::compute::service::authenticate_agent(&s.app, &secret)
        .await
        .unwrap();
    secret
}

#[allow(clippy::too_many_lines)]
async fn serve_run_lifecycle(s: Server) {
    use axum::body::Body;
    use loamz_data_server::compute::serving::service::stop_idle;

    let ws = s.acme().await;
    s.assign(&ws, &[&bob()]).await;
    let schema = schema(&s, &ws).await;
    let root = format!("/api/v1/workspaces/{ws}");
    let mut def = definition();
    def["compute"] = json!("model worker");
    def["idle_minutes"] = json!(1);
    let made = s
        .post(
            &format!("{root}/securables"),
            &ana(),
            json!({
                "kind": "endpoint", "parent_id": schema, "name": "predictions", "definition": def
            }),
        )
        .await;
    assert_eq!(made.status, 201, "{}", made.text());
    let endpoint = format!("{root}/serving/{}", made.json()["id"].as_str().unwrap());
    let start = format!("{endpoint}/start");
    let stop = format!("{endpoint}/stop");
    let secret = online_agent(&s, &ws, "model worker").await;
    let other_agent = online_agent(&s, &ws, "other worker").await;

    assert_eq!(s.get(&endpoint, &ana()).await.json()["state"], "stopped");
    assert_eq!(
        s.get(&format!("{root}/serving"), &bob()).await.json()["items"],
        json!([])
    );
    assert_eq!(s.post(&start, &bob(), json!({})).await.status, 404);
    assert_eq!(s.post(&start, &ana(), json!({})).await.status, 404);
    let model = create_model(&s, &ws, schema).await;

    let queued = s.post(&start, &ana(), json!({})).await;
    assert_eq!(queued.status, 200, "{}", queued.text());
    assert_eq!(queued.json()["state"], "starting");
    assert_eq!(
        s.post(&stop, &ana(), json!({})).await.json()["state"],
        "stopped"
    );
    let lease = "/api/v1/agent/lease?wait_s=0";
    assert_eq!(
        s.send("POST", lease, Some(&secret), Body::empty())
            .await
            .status,
        204
    );

    let owner = ana();
    let (a, b) = tokio::join!(
        s.post(&start, &owner, json!({})),
        s.post(&start, &owner, json!({}))
    );
    assert!(a.status == 200 || b.status == 200);
    assert!(
        matches!(a.status, 200 | 409) && matches!(b.status, 200 | 409),
        "{} / {}",
        a.text(),
        b.text()
    );
    let leased = s.send("POST", lease, Some(&secret), Body::empty()).await;
    assert_eq!(leased.status, 200, "{}", leased.text());
    let leased = leased.json();
    assert_eq!(leased["run"]["kind"], "serve");
    assert_eq!(leased["run"]["spec"]["definition"]["alias"], "champion");
    assert_eq!(leased["limits"]["timeout_s"], 0);
    assert_eq!(leased["token"], "");
    assert!(leased["storage"].is_null());
    assert_eq!(
        s.send("POST", lease, Some(&secret), Body::empty())
            .await
            .status,
        204
    );
    let run = leased["run"]["id"].as_str().unwrap();
    let heartbeat = format!("/api/v1/agent/runs/{run}/heartbeat");
    let ready = format!("{heartbeat}?ready=true");
    assert_eq!(
        s.send("POST", &ready, Some(&other_agent), Body::empty())
            .await
            .status,
        404
    );
    assert_eq!(
        s.send("POST", &heartbeat, Some(&secret), Body::empty())
            .await
            .status,
        200
    );
    assert_eq!(s.get(&endpoint, &ana()).await.json()["state"], "starting");
    assert_eq!(
        s.send("POST", &ready, Some(&secret), Body::empty())
            .await
            .status,
        200
    );
    assert_eq!(s.get(&endpoint, &ana()).await.json()["state"], "ready");

    stop_idle(&s.app, loamz_data_server::kernel::now_ms())
        .await
        .unwrap();
    assert_eq!(s.get(&endpoint, &ana()).await.json()["state"], "ready");
    stop_idle(&s.app, loamz_data_server::kernel::now_ms() + 60_000)
        .await
        .unwrap();
    assert_eq!(s.get(&endpoint, &ana()).await.json()["state"], "stopped");
    assert_eq!(
        s.send("POST", &heartbeat, Some(&secret), Body::empty())
            .await
            .json()["cancel"],
        true
    );
    assert_eq!(s.post(&start, &ana(), json!({})).await.status, 409);

    let complete = format!("/api/v1/agent/runs/{run}/complete");
    let report = |state| Body::from(json!({"state": state, "exit_code": -1}).to_string());
    assert_eq!(
        s.send("POST", &complete, Some(&secret), report("cancelled"))
            .await
            .status,
        204
    );
    assert_eq!(
        s.post(&start, &ana(), json!({})).await.json()["state"],
        "starting"
    );
    let replacement = s
        .send("POST", lease, Some(&secret), Body::empty())
        .await
        .json();
    let next = replacement["run"]["id"].as_str().unwrap();
    assert_ne!(next, run);
    assert_eq!(
        s.send(
            "POST",
            &format!("/api/v1/agent/runs/{next}/complete"),
            Some(&secret),
            report("failed")
        )
        .await
        .status,
        204
    );
    assert_eq!(s.get(&endpoint, &ana()).await.json()["state"], "failed");
    assert_eq!(
        s.post(&stop, &ana(), json!({})).await.json()["state"],
        "stopped"
    );

    def["min_instances"] = json!(1);
    assert_eq!(s.put(&endpoint, &ana(), def).await.status, 204);
    assert_eq!(s.post(&start, &ana(), json!({})).await.status, 200);
    let pinned = s
        .send("POST", lease, Some(&secret), Body::empty())
        .await
        .json();
    let pinned_run = pinned["run"]["id"].as_str().unwrap();
    let pinned_heartbeat = format!("/api/v1/agent/runs/{pinned_run}/heartbeat?ready=true");
    assert_eq!(
        s.send("POST", &pinned_heartbeat, Some(&secret), Body::empty())
            .await
            .status,
        200
    );
    stop_idle(&s.app, loamz_data_server::kernel::now_ms() + 60_000)
        .await
        .unwrap();
    assert_eq!(s.get(&endpoint, &ana()).await.json()["state"], "ready");
    assert_eq!(
        s.delete(&format!("{root}/securables/{model}"), &ana())
            .await
            .status,
        202
    );
    assert_eq!(
        s.send("POST", &pinned_heartbeat, Some(&secret), Body::empty())
            .await
            .json()["cancel"],
        true
    );
    assert_eq!(s.get(&endpoint, &ana()).await.json()["state"], "stopped");
}
both!(serve_run_lifecycle);
