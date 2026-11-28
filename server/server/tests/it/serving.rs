//! Serving endpoint catalog and compute behaviour on both databases.

#![allow(clippy::unwrap_used)]

use std::fmt::Write as _;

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
    // A secret the endpoint names reaches its machine's lease, and only there.
    let value = "CANARY_MODEL_KEY_1";
    let saved = s
        .put(
            &format!("{root}/run-secrets/model_key"),
            &ana(),
            json!({"value": value}),
        )
        .await;
    assert_eq!(saved.status, 204, "{}", saved.text());
    def["env"] = json!({"LOAMZ_SECRET_MODEL_KEY": "model_key"});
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
    assert_eq!(leased["secrets"], json!({"LOAMZ_SECRET_MODEL_KEY": value}));
    assert!(!s.get(&endpoint, &ana()).await.text().contains(value));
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

async fn relay_endpoint(s: &Server, ws: &str) -> String {
    let schema = schema(s, ws).await;
    create_model(s, ws, schema.clone()).await;
    let made = s.post(&format!("/api/v1/workspaces/{ws}/securables"), &ana(), json!({
        "kind": "endpoint", "parent_id": schema, "name": "predictions",
        "definition": {"model": "ml.models.score", "alias": "champion", "compute": "model worker", "idle_minutes": 1}
    })).await;
    assert_eq!(made.status, 201, "{}", made.text());
    made.json()["id"].as_str().unwrap().to_owned()
}

async fn score(
    s: &Server,
    url: &str,
    who: &crate::common::Who,
    input: String,
) -> crate::common::Reply {
    s.send_with_header(
        "POST",
        url,
        Some(&crate::common::token(who)),
        axum::body::Body::from(input),
        Some(("content-type", "application/json")),
    )
    .await
}

async fn post_agent(
    s: &Server,
    url: &str,
    secret: &str,
    body: Option<Value>,
) -> crate::common::Reply {
    s.send(
        "POST",
        url,
        Some(secret),
        body.map_or_else(axum::body::Body::empty, |json| {
            axum::body::Body::from(json.to_string())
        }),
    )
    .await
}

async fn lease_for_relay(s: &Server, secret: &str) -> String {
    let leased = post_agent(s, "/api/v1/agent/lease?wait_s=1", secret, None).await;
    assert_eq!(leased.status, 200, "{}", leased.text());
    let leased = leased.json();
    assert_eq!(leased["run"]["kind"], "serve");
    let run = leased["run"]["id"].as_str().unwrap();
    let ready = post_agent(
        s,
        &format!("/api/v1/agent/runs/{run}/heartbeat?ready=true"),
        secret,
        None,
    )
    .await;
    assert_eq!(ready.status, 200, "{}", ready.text());
    assert_eq!(ready.json()["cancel"], false);
    run.to_owned()
}

#[allow(clippy::too_many_lines)]
async fn relay_scoring_uses_the_real_agent_routes(s: Server) {
    let ws = s.acme().await;
    let bob = bob();
    s.assign(&ws, &[&bob]).await;
    let endpoint = relay_endpoint(&s, &ws).await;
    let root = format!("/api/v1/workspaces/{ws}");
    let invoke = format!("{root}/serving/{endpoint}/invocations");
    let secret = online_agent(&s, &ws, "model worker").await;
    let other = online_agent(&s, &ws, "another worker").await;
    let input = json!({"dataframe_records": [{"name": "sample-input"}]});
    assert_eq!(
        score(&s, &invoke, &bob, input.to_string()).await.status,
        404
    );

    let parent: String = sqlx::query_scalar("SELECT parent_id FROM securables WHERE id = $1")
        .bind(&endpoint)
        .fetch_one(s.app.db.pool())
        .await
        .unwrap();
    s.grant(&ws, &ana(), &parent, "user:bob", "reader").await;
    assert_eq!(
        s.post(&format!("{root}/serving/{endpoint}/start"), &bob, json!({}))
            .await
            .status,
        404
    );
    assert_eq!(score(&s, &invoke, &bob, "[]".into()).await.status, 400);
    assert_eq!(
        score(&s, &invoke, &bob, " ".repeat(4 * 1024 * 1024 + 1))
            .await
            .status,
        413
    );

    let (response, (request, run)) = tokio::join!(
        score(&s, &invoke, &bob, input.to_string()),
        async {
            let run = lease_for_relay(&s, &secret).await;
            let next = format!("/api/v1/agent/serve/{run}/next?wait_s=1");
            assert_eq!(post_agent(&s, &next, &other, None).await.status, 404);
            let taken = post_agent(&s, &next, &secret, None).await;
            assert_eq!(taken.status, 200, "{}", taken.text());
            assert_eq!(taken.cache_control, "no-store");
            let taken = taken.json();
            assert_eq!(taken["body"], input);
            assert_eq!(taken["content_type"], "application/json");
            let request = taken["id"].as_str().unwrap();
            let respond = format!("/api/v1/agent/serve/{run}/respond/{request}");
            let answer = json!({"status": 422, "content_type": "application/json", "body": {"error": "sample-model-output"}});
            assert_eq!(
                post_agent(&s, &respond, &other, Some(answer.clone()))
                    .await
                    .status,
                404
            );
            assert_eq!(
                post_agent(
                    &s,
                    &format!("/api/v1/agent/serve/{run}/next?wait_s=0"),
                    &secret,
                    None
                )
                .await
                .status,
                204
            );
            let large = json!({"status": 200, "content_type": "application/json",
            "body": "x".repeat(4 * 1024 * 1024)});
            assert_eq!(
                post_agent(&s, &respond, &secret, Some(large)).await.status,
                413
            );
            let mut unsafe_answer = answer.clone();
            unsafe_answer["content_type"] = json!("text/html");
            assert_eq!(
                post_agent(&s, &respond, &secret, Some(unsafe_answer))
                    .await
                    .status,
                400
            );
            assert_eq!(
                post_agent(&s, &respond, &secret, Some(answer.clone()))
                    .await
                    .status,
                204
            );
            assert_eq!(
                post_agent(&s, &respond, &secret, Some(answer)).await.status,
                404
            );
            (request.to_owned(), run)
        }
    );
    assert_eq!(response.status, 422, "{}", response.text());
    assert_eq!(response.content_type, "application/json");
    assert_eq!(response.cache_control, "no-store");
    assert_eq!(response.header("x-content-type-options"), "nosniff");
    assert_eq!(response.json(), json!({"error": "sample-model-output"}));
    let status = s.get(&format!("{root}/serving/{endpoint}"), &bob).await;
    assert_eq!(status.status, 200, "{}", status.text());
    let status = status.json();
    assert_eq!(status["requests_24h"], 1);
    assert_eq!(status["errors_24h"], 1);
    assert_eq!(status["p50_ms"], status["p95_ms"]);
    assert!(status["p50_ms"].is_number());
    let call: (String, i64, i64, i64, i64) = sqlx::query_as(
        "SELECT person, at_ms, status, request_bytes, response_bytes FROM serving_calls WHERE id = $1",
    )
    .bind(&request).fetch_one(s.app.db.pool()).await.unwrap();
    assert_eq!(call.0, "bob");
    assert_eq!(status["last_request_ms"], call.1);
    assert_eq!(call.2, 422);
    assert_eq!(usize::try_from(call.3).unwrap(), input.to_string().len());
    assert_eq!(usize::try_from(call.4).unwrap(), response.bytes.len());

    let logs = format!("{root}/serving/{endpoint}/logs");
    assert_eq!(s.get(&logs, &ana()).await.json()["lines"], json!([]));
    assert_eq!(s.get(&logs, &bob).await.status, 404);
    let mut stdout = String::new();
    for i in 0..205 {
        writeln!(stdout, "line {i}").unwrap();
    }
    let report = json!({
        "state": "succeeded",
        "stdout": stdout,
        "stderr": "not stdout",
    });
    let completed = post_agent(
        &s,
        &format!("/api/v1/agent/runs/{run}/complete"),
        &secret,
        Some(report),
    )
    .await;
    assert_eq!(completed.status, 204, "{}", completed.text());
    let tail = s.get(&format!("{logs}?tail=2"), &ana()).await;
    assert_eq!(tail.cache_control, "no-store");
    assert_eq!(tail.json(), json!({"lines": ["line 203", "line 204"]}));
    let capped = s.get(&format!("{logs}?tail=1000"), &ana()).await.json();
    let lines = capped["lines"].as_array().unwrap();
    assert_eq!(lines.len(), 200);
    assert_eq!(lines[0], "line 5");
    assert_eq!(s.get(&logs, &bob).await.status, 404);

    let stored: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM serve_requests WHERE id = $1")
        .bind(request)
        .fetch_one(s.app.db.pool())
        .await
        .unwrap();
    assert_eq!(stored, 0);
    let payloads: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM audit WHERE target LIKE '%sample-input%' OR target LIKE '%sample-model-output%'",
    ).fetch_one(s.app.db.pool()).await.unwrap();
    assert_eq!(payloads, 0);
}
both!(relay_scoring_uses_the_real_agent_routes);

#[allow(clippy::too_many_lines)]
async fn relay_caps_concurrency_and_discards_expired_requests(s: Server) {
    use futures_util::future::join_all;

    let ws = s.acme().await;
    let endpoint = relay_endpoint(&s, &ws).await;
    let root = format!("/api/v1/workspaces/{ws}/serving/{endpoint}");
    let invoke = format!("{root}/invocations");
    let owner = ana();
    let secret = online_agent(&s, &ws, "model worker").await;
    assert_eq!(
        s.post(&format!("{root}/start"), &owner, json!({}))
            .await
            .status,
        200
    );
    let run = lease_for_relay(&s, &secret).await;
    let next = format!("/api/v1/agent/serve/{run}/next?wait_s=1");
    let calls =
        join_all((0..8).map(|n| score(&s, &invoke, &owner, json!({"inputs": [n]}).to_string())));
    let runner = async {
        let mut requests = Vec::new();
        for _ in 0..8 {
            let taken = post_agent(&s, &next, &secret, None).await;
            assert_eq!(taken.status, 200, "{}", taken.text());
            let taken = taken.json();
            requests.push(taken["id"].as_str().unwrap().to_owned());
        }
        assert_eq!(score(&s, &invoke, &owner, "{}".into()).await.status, 429);
        let now = loamz_data_server::kernel::now_ms();
        sqlx::query("UPDATE endpoint_defs SET activity_ms = $2 WHERE securable_id = $1")
            .bind(&endpoint)
            .bind(now - 60_001)
            .execute(s.app.db.pool())
            .await
            .unwrap();
        loamz_data_server::compute::serving::service::stop_idle(&s.app, now)
            .await
            .unwrap();
        assert_eq!(s.get(&root, &owner).await.json()["state"], "ready");

        let first = requests.pop().unwrap();
        let second = requests.pop().unwrap();
        // Move the stored deadlines back instead of waiting a minute. Test both expiry and the reaper.
        sqlx::query("UPDATE serve_requests SET deadline_ms = 0 WHERE id = $1 OR id = $2")
            .bind(&first)
            .bind(&second)
            .execute(s.app.db.pool())
            .await
            .unwrap();
        loamz_data_server::compute::serving::service::stop_idle(
            &s.app,
            loamz_data_server::kernel::now_ms(),
        )
        .await
        .unwrap();
        let answer = json!({"status": 200, "content_type": "application/json", "body": {"predictions": [1]}});
        assert_eq!(
            post_agent(
                &s,
                &format!("/api/v1/agent/serve/{run}/respond/{first}"),
                &secret,
                Some(answer.clone())
            )
            .await
            .status,
            404
        );

        for request in requests {
            let replied = post_agent(
                &s,
                &format!("/api/v1/agent/serve/{run}/respond/{request}"),
                &secret,
                Some(answer.clone()),
            )
            .await;
            assert_eq!(replied.status, 204, "{}", replied.text());
        }
    };
    let (answers, ()) = tokio::join!(calls, runner);
    assert_eq!(
        answers.iter().filter(|answer| answer.status == 504).count(),
        2
    );
    assert_eq!(
        answers.iter().filter(|answer| answer.status == 200).count(),
        6
    );
    sqlx::query(
        "UPDATE serving_calls SET latency_ms = CASE WHEN status >= 400 THEN 50 ELSE 10 END",
    )
    .execute(s.app.db.pool())
    .await
    .unwrap();
    let stats = s.get(&root, &owner).await.json();
    assert_eq!(stats["requests_24h"], 9);
    assert_eq!(stats["errors_24h"], 3);
    assert_eq!(stats["p50_ms"], 10);
    assert_eq!(stats["p95_ms"], 50);

    let yesterday = loamz_data_server::kernel::now_ms() - 86_400_001;
    sqlx::query("UPDATE serving_calls SET at_ms = $2 WHERE endpoint_id = $1 AND status >= 400")
        .bind(&endpoint)
        .bind(yesterday)
        .execute(s.app.db.pool())
        .await
        .unwrap();
    let stats = s.get(&root, &owner).await.json();
    assert_eq!(stats["requests_24h"], 6);
    assert_eq!(stats["errors_24h"], 0);
    assert_eq!(stats["p95_ms"], 10);

    let stored: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM serve_requests")
        .fetch_one(s.app.db.pool())
        .await
        .unwrap();
    assert_eq!(stored, 0);
}
both!(relay_caps_concurrency_and_discards_expired_requests);

/// An endpoint that names the feature views its model reads records them in lineage when it starts, and only if its owner may read them.
async fn serving_records_the_feature_views_an_endpoint_names(s: Server) {
    let ws = s.acme().await;
    let schema = schema(&s, &ws).await;
    let root = format!("/api/v1/workspaces/{ws}");
    let table = s
        .post(
            &format!("{root}/tables"),
            &ana(),
            json!({"parent_id": schema, "name": "events", "columns": [
                {"name": "user_id", "type": "long"}, {"name": "event_ts", "type": "timestamptz"}, {"name": "clicks", "type": "long"}]}),
        )
        .await;
    assert_eq!(table.status, 201, "{}", table.text());
    let view = s
        .post(
            &format!("{root}/securables"),
            &ana(),
            json!({"kind": "feature_view", "parent_id": schema, "name": "stats", "definition": {
                "entities": [{"name": "user", "key": "user_id", "type": "int64"}], "source": "ml.models.events", "timestamp": "event_ts",
                "features": [{"name": "clicks", "type": "int64"}]}}),
        )
        .await;
    assert_eq!(view.status, 201, "{}", view.text());
    let view = view.json()["id"].as_str().unwrap().to_owned();
    create_model(&s, &ws, schema.clone()).await;
    online_agent(&s, &ws, "model worker").await;
    let endpoint = |name: &str, views: Value| {
        let mut def = definition();
        def["feature_views"] = views;
        json!({"kind": "endpoint", "parent_id": schema, "name": name, "definition": def})
    };
    let missing = s
        .post(
            &format!("{root}/securables"),
            &ana(),
            endpoint("lost", json!(["ml.models.nothing"])),
        )
        .await;
    assert_eq!(missing.status, 201, "{}", missing.text());
    let lost = missing.json()["id"].as_str().unwrap().to_owned();
    assert_eq!(
        s.post(&format!("{root}/serving/{lost}/start"), &ana(), json!({}))
            .await
            .status,
        404
    );
    let made = s
        .post(
            &format!("{root}/securables"),
            &ana(),
            endpoint("predictions", json!(["ml.models.stats"])),
        )
        .await;
    assert_eq!(made.status, 201, "{}", made.text());
    let id = made.json()["id"].as_str().unwrap().to_owned();
    let started = s
        .post(&format!("{root}/serving/{id}/start"), &ana(), json!({}))
        .await;
    assert_eq!(started.status, 200, "{}", started.text());
    let graph = s
        .get(
            &format!("{root}/securables/{id}/lineage?direction=up"),
            &ana(),
        )
        .await
        .json();
    assert!(
        graph["edges"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["src"] == view.as_str() && e["dst"] == id.as_str()),
        "{graph}"
    );
}
both!(serving_records_the_feature_views_an_endpoint_names);
