//! The AI gateway (proposal 0015) against a fake `MLflow` that keeps endpoints, model definitions and provider keys per workspace, has roles and
//! grants, and answers a model call only to someone who holds the admin role or `USE` on the endpoint's generated id (as the real one does).
//! What matters: who may manage, that a key is never shown, that access written here becomes a grant there, and that a call is made as the person.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::too_many_lines)]

use crate::common;

use std::sync::{Arc, Mutex};

use axum::{Router, body::Body, extract::State, http::Request, response::IntoResponse};
use common::{Server, ana, bob, cy, fresh_db};
use serde_json::{Value, json};

const KEY: &str = "gateway-door-key-gateway-door-key-0123456789";
const SECRET: &str = "sk-provider-key-0123456789";

#[derive(Default)]
struct Fake {
    workspaces: Vec<String>,
    /// `(id, name, workspace)`
    roles: Vec<(i64, String, String)>,
    /// `(id, role, type, pattern, permission)`
    grants: Vec<(i64, i64, String, String, String)>,
    assigned: Vec<(String, i64)>,
    /// `(id, name, workspace, provider)`
    secrets: Vec<(String, String, String, String)>,
    /// `(id, secret id, workspace, model)`
    defs: Vec<(String, String, String, String)>,
    /// `(id, name, workspace, definition ids)`
    endpoints: Vec<(String, String, String, Vec<String>)>,
    /// `(person, path)` of every model call.
    calls: Vec<(String, String)>,
    /// `(workspace, trace)` as `MLflow` would list them, one per call.
    traces: Vec<(String, Value)>,
    counter: i64,
}

type Shared = Arc<Mutex<Fake>>;

async fn answer(State(f): State<Shared>, req: Request<Body>) -> impl IntoResponse {
    use axum::http::StatusCode;
    let (parts, body) = req.into_parts();
    let bytes = axum::body::to_bytes(body, 1 << 20).await.unwrap();
    let body: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    let path = parts.uri.path().trim_start_matches('/').to_owned();
    let query = parts.uri.query().unwrap_or_default().to_owned();
    let header = |n: &str| {
        parts
            .headers
            .get(n)
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned)
    };
    let person = header("x-loamz-identity")
        .map(|v| v.split('|').next().unwrap().to_owned())
        .unwrap_or_default();
    let ws = header("x-mlflow-workspace").unwrap_or_default();
    let method = parts.method.to_string();
    let mut f = f.lock().unwrap();
    f.counter += 1;
    let n = f.counter;
    let ok = |v: Value| {
        (
            StatusCode::OK,
            [("content-type", "application/json")],
            v.to_string(),
        )
    };
    let missing = || {
        (
            StatusCode::NOT_FOUND,
            [("content-type", "application/json")],
            json!({"error_code": "RESOURCE_DOES_NOT_EXIST", "message": "nope"}).to_string(),
        )
    };
    let id_of = |key: &str| {
        query
            .split('&')
            .find_map(|p| p.strip_prefix(&format!("{key}=")))
            .map(str::to_owned)
    };
    let secret_json = |s: &(String, String, String, String)| json!({"secret_id": s.0, "secret_name": s.1, "provider": s.3, "masked_values": {"api_key": "sk-...6789"}, "created_at": 1, "auth_config": {"api_base": "https://example.test/v1"}});
    let def_json = |f: &Fake, d: &(String, String, String, String)| {
        let secret = f.secrets.iter().find(|s| s.0 == d.1).unwrap();
        json!({"model_definition_id": d.0, "name": d.0, "secret_id": d.1, "secret_name": secret.1, "provider": secret.3, "model_name": d.3})
    };
    let endpoint_json = |f: &Fake, e: &(String, String, String, Vec<String>)| {
        let maps: Vec<Value> = e.3.iter().map(|d| json!({"model_definition_id": d, "model_definition": def_json(f, f.defs.iter().find(|x| &x.0 == d).unwrap()), "weight": 1.0, "linkage_type": "PRIMARY"})).collect();
        json!({"endpoint_id": e.0, "name": e.1, "created_at": 2, "experiment_id": "1", "model_mappings": maps})
    };
    // May this person call this endpoint? The admin role of the workspace, or USE on its id.
    let may_call = |f: &Fake, endpoint: &str| {
        let roles_of: Vec<i64> = f
            .assigned
            .iter()
            .filter(|a| a.0 == person)
            .map(|a| a.1)
            .collect();
        let admin = f
            .roles
            .iter()
            .any(|r| roles_of.contains(&r.0) && r.1 == "admin" && r.2 == ws);
        admin
            || f.grants.iter().any(|g| {
                roles_of.contains(&g.1)
                    && g.2 == "gateway_endpoint"
                    && g.3 == endpoint
                    && g.4 == "USE"
            })
    };
    match (method.as_str(), path.as_str()) {
        ("GET", p) if p.starts_with("api/3.0/mlflow/workspaces/") => {
            let name = p.rsplit('/').next().unwrap();
            if f.workspaces.iter().any(|w| w == name) {
                ok(json!({}))
            } else {
                missing()
            }
        }
        ("POST", "api/3.0/mlflow/workspaces") => {
            let name = body["name"].as_str().unwrap().to_owned();
            for role in ["admin", "user"] {
                let id = i64::try_from(f.roles.len()).unwrap() + 1;
                f.roles.push((id, role.to_owned(), name.clone()));
            }
            f.workspaces.push(name);
            ok(json!({}))
        }
        ("POST", "api/2.0/mlflow/users/create") => ok(json!({})),
        ("GET", "api/3.0/mlflow/roles/list") => {
            let w = id_of("workspace").unwrap();
            let roles: Vec<Value> = f
                .roles
                .iter()
                .filter(|r| r.2 == w)
                .map(|r| json!({"id": r.0, "name": r.1, "workspace": r.2}))
                .collect();
            ok(json!({"roles": roles}))
        }
        ("POST", "api/3.0/mlflow/roles/create") => {
            let id = i64::try_from(f.roles.len()).unwrap() + 1;
            f.roles.push((
                id,
                body["name"].as_str().unwrap().to_owned(),
                body["workspace"].as_str().unwrap().to_owned(),
            ));
            ok(json!({"role": {"id": id}}))
        }
        ("POST", "api/3.0/mlflow/roles/assign") => {
            f.assigned.push((
                body["username"].as_str().unwrap().to_owned(),
                body["role_id"].as_i64().unwrap(),
            ));
            ok(json!({}))
        }
        ("DELETE", "api/3.0/mlflow/roles/unassign") => {
            let (u, r) = (
                body["username"].as_str().unwrap().to_owned(),
                body["role_id"].as_i64().unwrap(),
            );
            f.assigned.retain(|a| !(a.0 == u && a.1 == r));
            ok(json!({}))
        }
        ("GET", "api/3.0/mlflow/roles/permissions/list") => {
            let role: i64 = id_of("role_id").unwrap().parse().unwrap();
            let held: Vec<Value> = f.grants.iter().filter(|g| g.1 == role).map(|g| json!({"id": g.0, "resource_type": g.2, "resource_pattern": g.3, "permission": g.4})).collect();
            ok(json!({"role_permissions": held}))
        }
        ("POST", "api/3.0/mlflow/roles/permissions/add") => {
            f.grants.push((
                n + 100,
                body["role_id"].as_i64().unwrap(),
                body["resource_type"].as_str().unwrap().to_owned(),
                body["resource_pattern"].as_str().unwrap().to_owned(),
                body["permission"].as_str().unwrap().to_owned(),
            ));
            ok(json!({}))
        }
        ("DELETE", "api/3.0/mlflow/roles/permissions/remove") => {
            let id = body["role_permission_id"].as_i64().unwrap();
            f.grants.retain(|g| g.0 != id);
            ok(json!({}))
        }
        ("POST", "api/3.0/mlflow/gateway/secrets/create") => {
            let s = (
                format!("s-{n}"),
                body["secret_name"].as_str().unwrap().to_owned(),
                ws.clone(),
                body["provider"].as_str().unwrap().to_owned(),
            );
            assert!(body["secret_value"]["api_key"].as_str().unwrap().len() > 8);
            f.secrets.push(s.clone());
            ok(json!({"secret": secret_json(&s)}))
        }
        ("GET", "api/3.0/mlflow/gateway/secrets/list") => {
            let items: Vec<Value> = f
                .secrets
                .iter()
                .filter(|s| s.2 == ws)
                .map(secret_json)
                .collect();
            ok(json!({"secrets": items}))
        }
        ("POST", "api/3.0/mlflow/gateway/secrets/update") => {
            let id = body["secret_id"].as_str().unwrap();
            match f.secrets.iter().find(|s| s.0 == id) {
                Some(s) => ok(json!({"secret": secret_json(s)})),
                None => missing(),
            }
        }
        ("DELETE", "api/3.0/mlflow/gateway/secrets/delete") => {
            let id = body["secret_id"].as_str().unwrap().to_owned();
            f.secrets.retain(|s| s.0 != id);
            ok(json!({}))
        }
        ("POST", "api/3.0/mlflow/gateway/model-definitions/create") => {
            let d = (
                format!("d-{n}"),
                body["secret_id"].as_str().unwrap().to_owned(),
                ws.clone(),
                body["model_name"].as_str().unwrap().to_owned(),
            );
            f.defs.push(d.clone());
            let j = def_json(&f, &d);
            ok(json!({"model_definition": j}))
        }
        ("DELETE", "api/3.0/mlflow/gateway/model-definitions/delete") => {
            let id = body["model_definition_id"].as_str().unwrap().to_owned();
            f.defs.retain(|d| d.0 != id);
            ok(json!({}))
        }
        ("POST", "api/3.0/mlflow/gateway/endpoints/create") => {
            let ids: Vec<String> = body["model_configs"]
                .as_array()
                .unwrap()
                .iter()
                .map(|c| c["model_definition_id"].as_str().unwrap().to_owned())
                .collect();
            let e = (
                format!("e-{n}"),
                body["name"].as_str().unwrap().to_owned(),
                ws.clone(),
                ids,
            );
            f.endpoints.push(e.clone());
            let j = endpoint_json(&f, &e);
            ok(json!({"endpoint": j}))
        }
        ("GET", "api/3.0/mlflow/gateway/endpoints/list") => {
            let items: Vec<Value> = f
                .endpoints
                .iter()
                .filter(|e| e.2 == ws)
                .map(|e| endpoint_json(&f, e))
                .collect();
            ok(json!({"endpoints": items}))
        }
        ("DELETE", "api/3.0/mlflow/gateway/endpoints/delete") => {
            let id = body["endpoint_id"].as_str().unwrap().to_owned();
            f.endpoints.retain(|e| e.0 != id);
            ok(json!({}))
        }
        ("POST", "api/3.0/mlflow/traces/search") => {
            let mut mine: Vec<Value> = f
                .traces
                .iter()
                .filter(|t| t.0 == ws)
                .map(|t| t.1.clone())
                .collect();
            mine.reverse();
            ok(json!({"traces": mine}))
        }
        ("POST", p)
            if p == "gateway/mlflow/v1/chat/completions"
                || (p.starts_with("gateway/") && p.ends_with("/mlflow/invocations")) =>
        {
            let name = if p.ends_with("/mlflow/invocations") {
                p.split('/').nth(1).unwrap().to_owned()
            } else {
                body["model"].as_str().unwrap().to_owned()
            };
            let Some(e) = f
                .endpoints
                .iter()
                .find(|e| e.1 == name && e.2 == ws)
                .cloned()
            else {
                return missing();
            };
            if !may_call(&f, &e.0) {
                return (
                    StatusCode::FORBIDDEN,
                    [("content-type", "application/json")],
                    json!({"message": "Permission denied"}).to_string(),
                );
            }
            f.calls.push((person.clone(), p.to_owned()));
            let trace = json!({"trace_id": format!("tr-{n}"), "request_time": chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true), "execution_duration": "0.5s", "state": "OK",
                "trace_metadata": {"mlflow.auth.username": person, "mlflow.gateway.endpointId": e.0, "mlflow.trace.tokenUsage": "{\"input_tokens\": 1000, \"output_tokens\": 500, \"total_tokens\": 1500}"}});
            f.traces.push((ws.clone(), trace));
            ok(
                json!({"choices": [{"message": {"role": "assistant", "content": "fake answer"}}], "data": [{"embedding": [0.1, 0.2]}]}),
            )
        }
        _ => {
            eprintln!("fake MLflow: no route for {method} {path}");
            missing()
        }
    }
}

async fn start() -> (String, Shared) {
    let fake: Shared = Arc::default();
    let router = Router::new().fallback(answer).with_state(fake.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    (url, fake)
}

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
