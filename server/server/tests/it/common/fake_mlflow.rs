//! A fake `MLflow` for the tests of what the AI gateway makes possible: it keeps endpoints, model definitions and provider keys per workspace, has
//! roles and grants, and answers a model call only to someone who holds the admin role or `USE` on the endpoint's generated id (as the real one
//! does). With `upstream` set it passes a model call on to that OpenAI-compatible provider, as the real one does; without, it answers a fixed text.

#![allow(
    dead_code,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines
)]

use std::sync::{Arc, Mutex};

use axum::{
    Router,
    body::Body,
    extract::State,
    http::{Request, StatusCode},
    response::IntoResponse,
};
use serde_json::{Value, json};

pub const KEY: &str = "gateway-door-key-gateway-door-key-0123456789";
pub const SECRET: &str = "sk-provider-key-0123456789";

#[derive(Default)]
pub struct Fake {
    pub workspaces: Vec<String>,
    /// `(id, name, workspace)`
    pub roles: Vec<(i64, String, String)>,
    /// `(id, role, type, pattern, permission)`
    pub grants: Vec<(i64, i64, String, String, String)>,
    pub assigned: Vec<(String, i64)>,
    /// `(id, name, workspace, provider)`
    pub secrets: Vec<(String, String, String, String)>,
    /// `(id, secret id, workspace, model)`
    pub defs: Vec<(String, String, String, String)>,
    /// `(id, name, workspace, definition ids)`
    pub endpoints: Vec<(String, String, String, Vec<String>)>,
    /// `(person, path)` of every model call.
    pub calls: Vec<(String, String)>,
    /// `(workspace, trace)` as `MLflow` would list them, one per call.
    pub traces: Vec<(String, Value)>,
    pub counter: i64,
    /// The address of an OpenAI-compatible provider that model calls are passed on to (the real `MLflow` does); none: a fixed answer.
    pub upstream: Option<String>,
}

pub type Shared = Arc<Mutex<Fake>>;

type Reply = (StatusCode, [(&'static str, &'static str); 1], String);

enum Step {
    Reply(Reply),
    /// A model call, to be passed on to the provider (once the lock on the fake is let go).
    Forward {
        upstream: String,
        path: &'static str,
        sent: Value,
    },
}

async fn answer(State(f): State<Shared>, req: Request<Body>) -> impl IntoResponse {
    let (parts, body) = req.into_parts();
    let bytes = axum::body::to_bytes(body, 1 << 20).await.unwrap();
    match decide(&f, &parts, &bytes) {
        Step::Reply(reply) => reply,
        Step::Forward {
            upstream,
            path,
            sent,
        } => {
            let reply = reqwest::Client::new()
                .post(format!("{upstream}/{path}"))
                .json(&sent)
                .send()
                .await
                .unwrap();
            let status = StatusCode::from_u16(reply.status().as_u16()).unwrap();
            (
                status,
                [("content-type", "application/json")],
                reply.text().await.unwrap(),
            )
        }
    }
}

fn decide(f: &Shared, parts: &axum::http::request::Parts, bytes: &[u8]) -> Step {
    let body: Value = serde_json::from_slice(bytes).unwrap_or(Value::Null);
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
    Step::Reply(match (method.as_str(), path.as_str()) {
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
                return Step::Reply(missing());
            };
            if !may_call(&f, &e.0) {
                return Step::Reply((
                    StatusCode::FORBIDDEN,
                    [("content-type", "application/json")],
                    json!({"message": "Permission denied"}).to_string(),
                ));
            }
            f.calls.push((person.clone(), p.to_owned()));
            let trace = json!({"trace_id": format!("tr-{n}"), "request_time": chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true), "execution_duration": "0.5s", "state": "OK",
                "trace_metadata": {"mlflow.auth.username": person, "mlflow.gateway.endpointId": e.0, "mlflow.trace.tokenUsage": "{\"input_tokens\": 1000, \"output_tokens\": 500, \"total_tokens\": 1500}"}});
            f.traces.push((ws.clone(), trace));
            let Some(upstream) = f.upstream.clone() else {
                return Step::Reply(ok(
                    json!({"choices": [{"message": {"role": "assistant", "content": "fake answer"}}], "data": [{"embedding": [0.1, 0.2]}]}),
                ));
            };
            let model = f
                .defs
                .iter()
                .find(|d| Some(&d.0) == e.3.first())
                .map(|d| d.3.clone())
                .unwrap();
            let (path, mut sent) = if p.ends_with("/mlflow/invocations") {
                ("v1/embeddings", json!({"input": body["input"]}))
            } else {
                ("v1/chat/completions", body.clone())
            };
            sent["model"] = json!(model);
            return Step::Forward {
                upstream,
                path,
                sent,
            };
        }
        _ => {
            eprintln!("fake MLflow: no route for {method} {path}");
            missing()
        }
    })
}

pub async fn start() -> (String, Shared) {
    let fake: Shared = Arc::default();
    let router = Router::new().fallback(answer).with_state(fake.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    (url, fake)
}
