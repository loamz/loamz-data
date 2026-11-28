//! The AI gateway (proposal 0015) against a fake `MLflow` (see `common/fake_mlflow.rs`).
//! What matters: who may manage, that a key is never shown, that access written here becomes a grant there, and that a call is made as the person.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::too_many_lines)]

use crate::common;

use common::fake_mlflow::{KEY, SECRET, Shared, start};
use common::{Server, ana, bob, cy, fresh_db};
use serde_json::json;

macro_rules! gateway {
    ($name:ident) => {
        mod $name {
            use super::*;
            #[tokio::test]
            async fn sqlite() {
                let (url, fake) = start().await;
                super::$name(
                    common::server_with_native_mlflow(fresh_db(false).await, url, KEY).await,
                    fake,
                )
                .await;
            }
            #[tokio::test]
            #[ignore = "needs LOAMZ_TEST_POSTGRES_URL"]
            async fn postgres() {
                let (url, fake) = start().await;
                super::$name(
                    common::server_with_native_mlflow(fresh_db(true).await, url, KEY).await,
                    fake,
                )
                .await;
            }
        }
    };
}

async fn setup(s: &Server, ws: &str) {
    let key = s
        .post(
            &format!("/api/v1/workspaces/{ws}/gateway/secrets"),
            &ana(),
            json!({"name": "openai-main", "provider": "openai", "api_key": SECRET}),
        )
        .await;
    assert_eq!(key.status, 201, "{}", key.text());
    let made = s.post(&format!("/api/v1/workspaces/{ws}/gateway/endpoints"), &ana(), json!({"name": "chat", "description": "General chat", "models": [{"provider": "openai", "model": "gpt-4o-mini", "secret": "openai-main"}]})).await;
    assert_eq!(made.status, 201, "{}", made.text());
}

async fn admins_manage_keys_and_endpoints_and_a_key_is_never_shown(s: Server, fake: Shared) {
    let ws = s.acme().await;
    s.assign(&ws, &[&bob()]).await;
    setup(&s, &ws).await;
    let base = format!("/api/v1/workspaces/{ws}/gateway");
    // Members cannot manage: they are told nothing is there.
    for (method, path, body) in [
        ("GET", "/secrets", json!({})),
        (
            "POST",
            "/secrets",
            json!({"name": "mine", "provider": "openai", "api_key": "x".repeat(20)}),
        ),
        (
            "POST",
            "/endpoints",
            json!({"name": "mine", "models": [{"provider": "openai", "model": "m", "secret": "openai-main"}]}),
        ),
    ] {
        let r = s
            .call(method, &format!("{base}{path}"), &bob(), Some(body))
            .await;
        assert_eq!(r.status, 404, "{method} {path}: {}", r.text());
    }
    // The key never comes back, in any answer.
    let keys = s.get(&format!("{base}/secrets"), &ana()).await;
    assert_eq!(keys.status, 200);
    assert!(
        !keys.text().contains(SECRET)
            && !keys.text().contains("masked")
            && !keys.text().contains("sk-"),
        "{}",
        keys.text()
    );
    assert_eq!(keys.json()["items"][0]["name"], "openai-main");
    let endpoints = s.get(&format!("{base}/endpoints"), &ana()).await;
    let item = &endpoints.json()["items"][0];
    assert_eq!(
        (
            item["name"].as_str(),
            item["description"].as_str(),
            item["kind"].as_str()
        ),
        (Some("chat"), Some("General chat"), Some("chat"))
    );
    assert_eq!(item["models"][0]["secret"], "openai-main");
    // A member sees no endpoint until given one.
    assert_eq!(
        s.get(&format!("{base}/endpoints"), &bob()).await.json()["items"],
        json!([])
    );
    assert_eq!(
        s.get(&format!("{base}/v1/models"), &bob()).await.json()["data"],
        json!([])
    );
    // A key in use cannot be deleted; an unused one can; an unknown key is "not found".
    assert_eq!(
        s.delete(&format!("{base}/secrets/openai-main"), &ana())
            .await
            .status,
        409
    );
    assert_eq!(
        s.delete(&format!("{base}/secrets/nope"), &ana())
            .await
            .status,
        404
    );
    // A refused endpoint leaves nothing behind in MLflow.
    let before = fake.lock().unwrap().defs.len();
    let bad = s.post(&format!("{base}/endpoints"), &ana(), json!({"name": "oops", "models": [{"provider": "openai", "model": "m", "secret": "openai-main"}, {"provider": "openai", "model": "m", "secret": "no-such-key"}]})).await;
    assert_eq!(bad.status, 400, "{}", bad.text());
    assert_eq!(
        fake.lock().unwrap().defs.len(),
        before,
        "what was made first is taken back"
    );
    // Audited.
    let org: String = sqlx::query_scalar("SELECT org_id FROM workspaces WHERE id = $1")
        .bind(&ws)
        .fetch_one(s.app.db.pool())
        .await
        .unwrap();
    let n: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit WHERE org_id = $1 AND action LIKE 'gateway.%'",
    )
    .bind(&org)
    .fetch_one(s.app.db.pool())
    .await
    .unwrap();
    assert!(n >= 2, "{n}");
}
gateway!(admins_manage_keys_and_endpoints_and_a_key_is_never_shown);

async fn access_written_here_is_a_grant_there_and_a_call_is_made_as_the_person(
    s: Server,
    fake: Shared,
) {
    let ws = s.acme().await;
    s.assign(&ws, &[&bob(), &cy()]).await;
    setup(&s, &ws).await;
    let base = format!("/api/v1/workspaces/{ws}/gateway");
    let id = s.get(&format!("{base}/endpoints"), &ana()).await.json()["items"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let chat = json!({"model": "chat", "messages": [{"role": "user", "content": "hello"}]});
    // Before access: not found, and nothing reached the provider as bob.
    let before = s
        .post(&format!("{base}/v1/chat/completions"), &bob(), chat.clone())
        .await;
    assert_eq!(before.status, 404, "{}", before.text());
    // Access to bob (a person) only.
    let put = s
        .put(
            &format!("{base}/endpoints/{id}/access"),
            &ana(),
            json!({"principals": [{"principal": bob().id(), "can": "use"}]}),
        )
        .await;
    assert_eq!(put.status, 200, "{}", put.text());
    assert_eq!(put.json()["principals"].as_array().unwrap().len(), 1);
    assert_eq!(
        s.get(&format!("{base}/v1/models"), &bob()).await.json()["data"][0]["id"],
        "chat"
    );
    let after = s
        .post(&format!("{base}/v1/chat/completions"), &bob(), chat.clone())
        .await;
    assert_eq!(after.status, 200, "{}", after.text());
    assert!(after.text().contains("fake answer"));
    {
        let f = fake.lock().unwrap();
        assert!(
            f.calls
                .iter()
                .any(|(p, path)| p == "bob" && path == "gateway/mlflow/v1/chat/completions"),
            "the call is made as the person: {:?}",
            f.calls
        );
        assert!(
            f.grants
                .iter()
                .any(|g| g.2 == "gateway_endpoint" && g.3 == id && g.4 == "USE"),
            "USE on the generated id: {:?}",
            f.grants
        );
    }
    // Someone else of the workspace, not given access: still nothing.
    assert_eq!(
        s.post(&format!("{base}/v1/chat/completions"), &cy(), chat.clone())
            .await
            .status,
        404
    );
    // Embeddings go to the endpoint's invocations.
    let emb = s
        .post(
            &format!("{base}/v1/embeddings"),
            &bob(),
            json!({"model": "chat", "input": ["a"]}),
        )
        .await;
    assert_eq!(emb.status, 200, "{}", emb.text());
    assert!(
        fake.lock()
            .unwrap()
            .calls
            .iter()
            .any(|(p, path)| p == "bob" && path == "gateway/chat/mlflow/invocations")
    );
    // A request that names no endpoint, or is too large, is refused; a name that tries to escape is nothing.
    assert_eq!(
        s.post(
            &format!("{base}/v1/chat/completions"),
            &bob(),
            json!({"messages": []})
        )
        .await
        .status,
        400
    );
    assert_eq!(
        s.post(
            &format!("{base}/v1/embeddings"),
            &ana(),
            json!({"model": "../x", "input": ["a"]})
        )
        .await
        .status,
        404
    );
    // Taking the access away takes the grant away on the next sync, and the call with it.
    let none = s
        .put(
            &format!("{base}/endpoints/{id}/access"),
            &ana(),
            json!({"principals": []}),
        )
        .await;
    assert_eq!(none.status, 200);
    assert_eq!(
        s.post(&format!("{base}/v1/chat/completions"), &bob(), chat)
            .await
            .status,
        404
    );
    // Deleting the endpoint takes its definitions and its access with it.
    assert_eq!(
        s.delete(&format!("{base}/endpoints/{id}"), &ana())
            .await
            .status,
        204
    );
    assert!(fake.lock().unwrap().defs.is_empty() && fake.lock().unwrap().endpoints.is_empty());
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM gateway_access")
        .fetch_one(s.app.db.pool())
        .await
        .unwrap();
    assert_eq!(left, 0);
}
gateway!(access_written_here_is_a_grant_there_and_a_call_is_made_as_the_person);

async fn usage_is_counted_once_per_call_and_budgets_refuse_at_the_amount(s: Server, _fake: Shared) {
    let ws = s.acme().await;
    s.assign(&ws, &[&bob(), &cy()]).await;
    setup(&s, &ws).await;
    let base = format!("/api/v1/workspaces/{ws}/gateway");
    let id = s.get(&format!("{base}/endpoints"), &ana()).await.json()["items"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    s.put(
        &format!("{base}/endpoints/{id}/access"),
        &ana(),
        json!({"principals": [{"principal": bob().id()}]}),
    )
    .await;
    let chat = json!({"model": "chat", "messages": [{"role": "user", "content": "hello"}]});
    assert_eq!(
        s.post(&format!("{base}/v1/chat/completions"), &ana(), chat.clone())
            .await
            .status,
        200
    );
    assert_eq!(
        s.post(&format!("{base}/v1/chat/completions"), &bob(), chat.clone())
            .await
            .status,
        200
    );
    assert_eq!(
        loamz_data_server::ai::gateway::usage::sync_workspace(&s.app, &ws)
            .await
            .unwrap(),
        2
    );
    assert_eq!(
        loamz_data_server::ai::gateway::usage::sync_workspace(&s.app, &ws)
            .await
            .unwrap(),
        0,
        "a trace is counted once"
    );

    // Usage: an admin sees everyone, a member only themselves, someone who never called sees nothing.
    let by_person = s.get(&format!("{base}/usage?by=person"), &ana()).await;
    assert_eq!(by_person.status, 200, "{}", by_person.text());
    assert_eq!(by_person.json()["items"].as_array().unwrap().len(), 2);
    assert_eq!(by_person.json()["total"]["requests"], 2);
    assert_eq!(by_person.json()["total"]["input_tokens"], 2000);
    assert!((by_person.json()["total"]["cost_usd"].as_f64().unwrap() - 0.0009).abs() < 1e-9);
    let own = s
        .get(&format!("{base}/usage?by=person"), &bob())
        .await
        .json();
    assert_eq!(own["items"].as_array().unwrap().len(), 1);
    assert_eq!(own["items"][0]["key"], bob().id());
    assert_eq!(
        s.get(&format!("{base}/usage?by=person"), &cy())
            .await
            .json()["items"],
        json!([])
    );
    assert_eq!(
        s.get(&format!("{base}/usage?by=endpoint"), &ana())
            .await
            .json()["items"][0]["label"],
        "chat"
    );
    assert_eq!(
        s.get(&format!("{base}/usage?by=day"), &ana()).await.json()["items"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        s.get(&format!("{base}/usage?by=year"), &ana()).await.status,
        400
    );
    // The call list: everyone's for an admin, one's own for a member.
    assert_eq!(
        s.get(&format!("{base}/traces"), &ana()).await.json()["items"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    let mine = s
        .get(&format!("{base}/traces?person=user:nobody"), &bob())
        .await
        .json();
    assert_eq!(
        mine["items"].as_array().unwrap().len(),
        1,
        "a member cannot ask for someone else's"
    );

    // Budgets belong to admins.
    for (method, body) in [
        ("GET", json!({})),
        (
            "PUT",
            json!({"scope": "workspace", "amount_usd": 1.0, "period": "day", "action": "reject"}),
        ),
    ] {
        assert_eq!(
            s.call(method, &format!("{base}/budgets"), &bob(), Some(body))
                .await
                .status,
            404
        );
    }
    for bad in [
        json!({"scope": "workspace", "amount_usd": 0.0, "period": "day", "action": "reject"}),
        json!({"scope": "weekly", "amount_usd": 1.0, "period": "day", "action": "reject"}),
        json!({"scope": "endpoint", "target": "e-none", "amount_usd": 1.0, "period": "day", "action": "reject"}),
        json!({"scope": "person", "target": "bob", "amount_usd": 1.0, "period": "day", "action": "reject"}),
        json!({"scope": "workspace", "amount_usd": 1.0, "period": "year", "action": "reject"}),
    ] {
        assert_eq!(
            s.put(&format!("{base}/budgets"), &ana(), bad.clone())
                .await
                .status,
            400,
            "{bad}"
        );
    }
    // A budget of bob's own, smaller than what one call costs (0.00045 USD): his next call is refused, anyone else's goes on.
    let made = s.put(&format!("{base}/budgets"), &ana(), json!({"scope": "person", "target": bob().id(), "amount_usd": 0.0001, "period": "day", "action": "reject"})).await;
    assert_eq!(made.status, 201, "{}", made.text());
    assert!(made.json()["spent_usd"].as_f64().unwrap() > 0.0001);
    let refused = s
        .post(&format!("{base}/v1/chat/completions"), &bob(), chat.clone())
        .await;
    assert_eq!(refused.status, 429, "{}", refused.text());
    assert!(refused.text().contains("budget"));
    assert_eq!(
        s.post(&format!("{base}/v1/chat/completions"), &ana(), chat.clone())
            .await
            .status,
        200
    );
    // An alert budget never refuses; deleting the refusing one lets bob in again.
    let alert = s.put(&format!("{base}/budgets"), &ana(), json!({"scope": "workspace", "amount_usd": 0.0001, "period": "month", "action": "alert"})).await;
    assert_eq!(alert.status, 201);
    assert_eq!(
        s.get(&format!("{base}/budgets"), &ana()).await.json()["items"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    let budget_id = made.json()["id"].as_str().unwrap().to_owned();
    assert_eq!(
        s.delete(&format!("{base}/budgets/{budget_id}"), &ana())
            .await
            .status,
        204
    );
    assert_eq!(
        s.delete(&format!("{base}/budgets/{budget_id}"), &ana())
            .await
            .status,
        404
    );
    assert_eq!(
        s.post(&format!("{base}/v1/chat/completions"), &bob(), chat)
            .await
            .status,
        200
    );
}
gateway!(usage_is_counted_once_per_call_and_budgets_refuse_at_the_amount);

/// What `MLflow`'s own Playground (framed at `/mlflow-ui/`) does: list the endpoints it may query, and send a message. Both go through our
/// door: only what the person may use is listed, a message is counted and held to budgets, and none of `MLflow`'s gateway administration is there.
async fn the_framed_playground_goes_through_our_door(s: Server, fake: Shared) {
    use axum::body::Body;
    let ws = s.acme().await;
    s.assign(&ws, &[&bob()]).await;
    setup(&s, &ws).await;
    let base = format!("/api/v1/workspaces/{ws}/gateway");
    let id = s.get(&format!("{base}/endpoints"), &ana()).await.json()["items"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let host = format!("m-{ws}.data.test");
    let ana_cookie = format!(
        "loamz_ml={}",
        crate::mlflow::ui_cookie_for(&s, &ws, &ana()).await
    );
    let bob_cookie = format!(
        "loamz_ml={}",
        crate::mlflow::ui_cookie_for(&s, &ws, &bob()).await
    );
    let page = |cookie: &str,
                method: &'static str,
                path: &'static str,
                body: Option<serde_json::Value>| {
        let (s, host, cookie) = (&s, host.clone(), cookie.to_owned());
        async move {
            s.send_with_headers(
                method,
                &format!("/mlflow-ui/{path}"),
                None,
                body.map_or_else(Body::empty, |b| Body::from(b.to_string())),
                &[
                    ("x-forwarded-host", host.as_str()),
                    ("cookie", cookie.as_str()),
                    ("content-type", "application/json"),
                ],
            )
            .await
        }
    };
    let list = "ajax-api/3.0/mlflow/gateway/endpoints/list";
    let chat = "gateway/mlflow/v1/chat/completions";
    let hello = json!({"model": "chat", "messages": [{"role": "user", "content": "hello"}]});

    // The list is what the person may use, in MLflow's shape, without the provider key's name or id or who made things.
    let seen = page(&ana_cookie, "GET", list, None).await;
    assert_eq!(seen.status, 200, "{}", seen.text());
    assert_eq!(seen.json()["endpoints"][0]["name"], "chat");
    assert_eq!(seen.json()["endpoints"][0]["endpoint_id"], id.as_str());
    assert_eq!(
        seen.json()["endpoints"][0]["model_mappings"][0]["model_definition"]["model_name"],
        "gpt-4o-mini"
    );
    for hidden in ["secret", "created_by", SECRET] {
        assert!(!seen.text().contains(hidden), "{hidden}: {}", seen.text());
    }
    // Bob has no access: the list is empty and a message is "not found"; it never reaches MLflow as him.
    assert_eq!(
        page(&bob_cookie, "GET", list, None).await.json()["endpoints"],
        json!([])
    );
    let refused = page(&bob_cookie, "POST", chat, Some(hello.clone())).await;
    assert_eq!(refused.status, 404, "{}", refused.text());
    assert!(
        fake.lock().unwrap().calls.iter().all(|(p, _)| p != "bob"),
        "{:?}",
        fake.lock().unwrap().calls
    );

    // A message from the page is answered, as the person, and counted under them like any call to the gateway.
    let sent = page(&ana_cookie, "POST", chat, Some(hello.clone())).await;
    assert_eq!(sent.status, 200, "{}", sent.text());
    assert!(sent.text().contains("fake answer"), "{}", sent.text());
    assert!(
        fake.lock()
            .unwrap()
            .calls
            .iter()
            .any(|(p, path)| p == "ana" && path == "gateway/mlflow/v1/chat/completions")
    );
    assert_eq!(
        loamz_data_server::ai::gateway::usage::sync_workspace(&s.app, &ws)
            .await
            .unwrap(),
        1
    );
    let usage = s.get(&format!("{base}/usage?by=person"), &ana()).await;
    assert_eq!(usage.json()["items"][0]["key"], ana().id());
    assert_eq!(usage.json()["items"][0]["requests"], 1);

    // Once the budget is used up, the next message from the page is refused (a budget this small is spent by the call above).
    let made = s.put(&format!("{base}/budgets"), &ana(), json!({"scope": "person", "target": ana().id(), "amount_usd": 0.0001, "period": "day", "action": "reject"})).await;
    assert_eq!(made.status, 201, "{}", made.text());
    let calls = fake.lock().unwrap().calls.len();
    let over = page(&ana_cookie, "POST", chat, Some(hello.clone())).await;
    assert_eq!(over.status, 429, "{}", over.text());
    assert!(over.text().contains("budget"), "{}", over.text());
    assert_eq!(
        fake.lock().unwrap().calls.len(),
        calls,
        "a refused call does not reach MLflow"
    );

    // Given access, bob lists the endpoint and sends a message.
    s.put(
        &format!("{base}/endpoints/{id}/access"),
        &ana(),
        json!({"principals": [{"principal": bob().id()}]}),
    )
    .await;
    assert_eq!(
        page(&bob_cookie, "GET", list, None).await.json()["endpoints"][0]["name"],
        "chat"
    );
    assert_eq!(
        page(&bob_cookie, "POST", chat, Some(hello.clone()))
            .await
            .status,
        200
    );

    // MLflow's gateway administration is not there, for anyone (an admin of the workspace included): not found, and nothing changed.
    let (keys, endpoints) = {
        let f = fake.lock().unwrap();
        (f.secrets.len(), f.endpoints.len())
    };
    for (method, path, body) in [
        ("GET", "ajax-api/3.0/mlflow/gateway/secrets/list", None),
        (
            "POST",
            "ajax-api/3.0/mlflow/gateway/secrets/create",
            Some(
                json!({"secret_name": "mine", "provider": "openai", "secret_value": {"api_key": "x"}}),
            ),
        ),
        (
            "POST",
            "ajax-api/3.0/mlflow/gateway/endpoints/create",
            Some(json!({"name": "mine"})),
        ),
        (
            "DELETE",
            "ajax-api/3.0/mlflow/gateway/endpoints/delete",
            Some(json!({"endpoint_id": id})),
        ),
        ("GET", "ajax-api/3.0/mlflow/gateway/budgets/list", None),
        ("GET", "ajax-api/3.0/mlflow/gateway/provider-config", None),
        ("GET", "ajax-api/3.0/mlflow/gateway/endpoints/get", None),
        (
            "POST",
            "gateway/assistant/mlflow/invocations",
            Some(json!({"input": ["a"]})),
        ),
        ("POST", "gateway/mlflow/v1/embeddings", Some(hello.clone())),
    ] {
        let r = page(&ana_cookie, method, path, body).await;
        assert_eq!(r.status, 404, "{method} {path}: {}", r.text());
    }
    let f = fake.lock().unwrap();
    assert_eq!((f.secrets.len(), f.endpoints.len()), (keys, endpoints));
}
gateway!(the_framed_playground_goes_through_our_door);

async fn an_agent_acting_for_a_person_uses_only_endpoints_both_were_given(
    s: Server,
    _fake: Shared,
) {
    let ws = s.acme().await;
    s.assign(&ws, &[&bob()]).await;
    setup(&s, &ws).await;
    let base = format!("/api/v1/workspaces/{ws}/gateway");
    let id = s.get(&format!("{base}/endpoints"), &ana()).await.json()["items"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    // The agents service is a member of the workspace, as for any agent that acts there.
    let joined = s
        .put(
            &format!("/api/v1/workspaces/{ws}/members"),
            &ana(),
            json!({"principal": "sp:loamz-agents", "role": "user"}),
        )
        .await;
    assert_eq!(joined.status, 204);
    let access = |principals: Vec<String>| {
        let url = format!("{base}/endpoints/{id}/access");
        let body = json!({"principals": principals.iter().map(|p| json!({"principal": p, "can": "use"})).collect::<Vec<_>>()});
        (url, body)
    };
    let (url, body) = access(vec![bob().id()]);
    assert_eq!(s.put(&url, &ana(), body).await.status, 200);
    let chat = json!({"model": "chat", "messages": [{"role": "user", "content": "hello"}]});
    let bob_agent = bob().via_client("loamz-agents");
    let ana_agent = ana().via_client("loamz-agents");
    let call = |who: common::Who| {
        let (s, base, chat) = (&s, &base, chat.clone());
        async move {
            s.post(&format!("{base}/v1/chat/completions"), &who, chat)
                .await
                .status
        }
    };
    let listed = |who: common::Who| {
        let (s, base) = (&s, &base);
        async move {
            s.get(&format!("{base}/v1/models"), &who).await.json()["data"]
                .as_array()
                .unwrap()
                .len()
        }
    };
    // Bob may use it himself; the agent acting for him may not, until the admin gives the agents service the endpoint too.
    assert_eq!(call(bob()).await, 200);
    assert_eq!(call(bob_agent.clone()).await, 404);
    assert_eq!(listed(bob_agent.clone()).await, 0);
    // An admin's agent is held to the same rule: the pair gets what both may do.
    assert_eq!(call(ana()).await, 200);
    assert_eq!(call(ana_agent.clone()).await, 404);
    let (url, body) = access(vec![bob().id(), "sp:loamz-agents".into()]);
    assert_eq!(s.put(&url, &ana(), body).await.status, 200);
    assert_eq!(call(bob_agent.clone()).await, 200);
    assert_eq!(listed(bob_agent.clone()).await, 1);
    let r = s
        .post(
            &format!("{base}/v1/chat/completions"),
            &ana_agent,
            chat.clone(),
        )
        .await;
    assert_eq!(r.status, 200, "{}", r.text());
    // The agent's access alone gives a person nothing: cy is not given the endpoint.
    s.assign(&ws, &[&cy()]).await;
    assert_eq!(call(cy().via_client("loamz-agents")).await, 404);
    // Taking the agent's access away takes it away again.
    let (url, body) = access(vec![bob().id()]);
    assert_eq!(s.put(&url, &ana(), body).await.status, 200);
    assert_eq!(call(bob_agent).await, 404);
}
gateway!(an_agent_acting_for_a_person_uses_only_endpoints_both_were_given);
