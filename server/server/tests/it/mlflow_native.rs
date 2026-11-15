//! `MLflow` with its own access control (proposal 0013), against a fake `MLflow` that has workspaces, people and roles and records every request.
//! What matters: who the Data server says it is, which workspace, what roles it writes from the catalog, and what the framed page may reach.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::too_many_lines)]

use crate::common;

use std::sync::{Arc, Mutex};

use axum::{Router, body::Body, extract::State, http::Request, response::IntoResponse};
use common::{Server, ana, bob, cy, fresh_db};
use serde_json::{Value, json};

const KEY: &str = "native-door-key-native-door-key-0123456789";

#[derive(Default)]
struct Fake {
    seen: Vec<Seen>,
    workspaces: Vec<String>,
    users: Vec<String>,
    /// `(id, name, workspace)`
    roles: Vec<(i64, String, String)>,
    /// `(id, role, type, pattern, permission)`
    grants: Vec<(i64, i64, String, String, String)>,
    assigned: Vec<(String, i64)>,
}

#[derive(Clone, Debug)]
struct Seen {
    method: String,
    path: String,
    person: Option<String>,
    workspace: Option<String>,
}

type Shared = Arc<Mutex<Fake>>;

async fn answer(State(f): State<Shared>, req: Request<Body>) -> impl IntoResponse {
    let (parts, body) = req.into_parts();
    let bytes = axum::body::to_bytes(body, 1 << 20).await.unwrap();
    let body: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    // `MLflow` serves its page's calls under `ajax-api/` and the client's under `api/`: the same operations.
    let path = parts
        .uri
        .path()
        .trim_start_matches('/')
        .replacen("ajax-api/", "api/", 1);
    let query = parts.uri.query().unwrap_or_default().to_owned();
    let header = |name: &str| {
        parts
            .headers
            .get(name)
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned)
    };
    let person = header("x-loamz-identity").map(|v| v.split('|').next().unwrap().to_owned());
    // The identity must be `person|seconds|64 hex`, signed with the door's key.
    if let Some(v) = header("x-loamz-identity") {
        let parts: Vec<&str> = v.rsplitn(3, '|').collect();
        assert_eq!(parts.len(), 3, "{v}");
        assert_eq!(parts[0].len(), 64, "{v}");
    }
    let method = parts.method.to_string();
    let mut f = f.lock().unwrap();
    f.seen.push(Seen {
        method: method.clone(),
        path: path.clone(),
        person: person.clone(),
        workspace: header("x-mlflow-workspace"),
    });
    let ok = |v: Value| (axum::http::StatusCode::OK, axum::Json(v));
    let missing = || {
        (
            axum::http::StatusCode::NOT_FOUND,
            axum::Json(json!({"error_code": "RESOURCE_DOES_NOT_EXIST", "message": "nope"})),
        )
    };
    let id_of = |q: &str, key: &str| {
        q.split('&')
            .find_map(|p| p.strip_prefix(&format!("{key}=")))
            .map(str::to_owned)
    };
    match (method.as_str(), path.as_str()) {
        ("GET", p) if p.starts_with("api/3.0/mlflow/workspaces/") => {
            let name = p.rsplit('/').next().unwrap();
            if f.workspaces.iter().any(|w| w == name) {
                ok(json!({"workspace": {"name": name}}))
            } else {
                missing()
            }
        }
        ("POST", "api/3.0/mlflow/workspaces") => {
            let name = body["name"].as_str().unwrap().to_owned();
            // As `MLflow` does: a workspace starts with an `admin` and a `user` role.
            for role in ["admin", "user"] {
                let id = i64::try_from(f.roles.len()).unwrap() + 1;
                f.roles.push((id, role.to_owned(), name.clone()));
            }
            f.workspaces.push(name);
            ok(json!({}))
        }
        ("POST", "api/2.0/mlflow/users/create") => {
            let u = body["username"].as_str().unwrap().to_owned();
            if f.users.contains(&u) {
                return (
                    axum::http::StatusCode::BAD_REQUEST,
                    axum::Json(
                        json!({"error_code": "RESOURCE_ALREADY_EXISTS", "message": "exists"}),
                    ),
                );
            }
            f.users.push(u);
            ok(json!({}))
        }
        ("GET", "api/3.0/mlflow/roles/list") => {
            let ws = id_of(&query, "workspace").unwrap();
            let roles: Vec<Value> = f
                .roles
                .iter()
                .filter(|r| r.2 == ws)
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
        ("GET", "api/3.0/mlflow/roles/permissions/list") => {
            let role: i64 = id_of(&query, "role_id").unwrap().parse().unwrap();
            let held: Vec<Value> = f.grants.iter().filter(|g| g.1 == role).map(|g| json!({"id": g.0, "resource_type": g.2, "resource_pattern": g.3, "permission": g.4})).collect();
            ok(json!({"role_permissions": held}))
        }
        ("POST", "api/3.0/mlflow/roles/permissions/add") => {
            let id = i64::try_from(f.grants.len()).unwrap() + 100;
            f.grants.push((
                id,
                body["role_id"].as_i64().unwrap(),
                body["resource_type"].as_str().unwrap().to_owned(),
                body["resource_pattern"].as_str().unwrap().to_owned(),
                body["permission"].as_str().unwrap().to_owned(),
            ));
            ok(json!({}))
        }
        ("PATCH", "api/3.0/mlflow/roles/permissions/update") => {
            let id = body["role_permission_id"].as_i64().unwrap();
            for g in &mut f.grants {
                if g.0 == id {
                    body["permission"].as_str().unwrap().clone_into(&mut g.4);
                }
            }
            ok(json!({}))
        }
        ("DELETE", "api/3.0/mlflow/roles/permissions/remove") => {
            let id = body["role_permission_id"].as_i64().unwrap();
            f.grants.retain(|g| g.0 != id);
            ok(json!({}))
        }
        ("POST", "api/2.0/mlflow/experiments/create") => ok(json!({"experiment_id": "7"})),
        ("GET", "api/2.0/mlflow/experiments/get") => {
            if id_of(&query, "experiment_id").as_deref() == Some("99") {
                (
                    axum::http::StatusCode::FORBIDDEN,
                    axum::Json(json!({"error_code": "PERMISSION_DENIED", "message": "no"})),
                )
            } else {
                ok(
                    json!({"experiment": {"experiment_id": "7", "name": "ai.main.churn", "artifact_location": "/srv/secret/path"}}),
                )
            }
        }
        _ => missing(),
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

fn roles_of(f: &Shared, person: &str) -> Vec<(String, String, String)> {
    let f = f.lock().unwrap();
    let ids: Vec<i64> = f
        .roles
        .iter()
        .filter(|r| r.1 == format!("loamz:{person}"))
        .map(|r| r.0)
        .collect();
    f.grants
        .iter()
        .filter(|g| ids.contains(&g.1))
        .map(|g| (g.2.clone(), g.3.clone(), g.4.clone()))
        .collect()
}

fn count(f: &Shared, method: &str, path: &str) -> usize {
    f.lock()
        .unwrap()
        .seen
        .iter()
        .filter(|s| s.method == method && s.path.contains(path))
        .count()
}

async fn native_mlflow_is_spoken_to_signed_and_roles_follow_the_catalog(s: Server, fake: Shared) {
    let ws = s.acme().await;
    s.assign(&ws, &[&bob()]).await;
    let catalog = s.make(&ws, &ana(), "catalog", "", "ai").await;
    let schema = s.make(&ws, &ana(), "schema", &catalog, "main").await;

    // A create through the gateway: the name is the person's own, the workspace is named, the call is signed as the service, and the workspace
    // was made first (without naming itself).
    let made = s
        .post(
            &format!("/api/v1/workspaces/{ws}/mlflow/api/2.0/mlflow/experiments/create"),
            &ana(),
            json!({"name": "ai.main.churn"}),
        )
        .await;
    assert_eq!(
        made.status,
        200,
        "{} {:?}",
        made.text(),
        fake.lock()
            .unwrap()
            .seen
            .iter()
            .map(|r| format!("{} {}", r.method, r.path))
            .collect::<Vec<_>>()
    );
    {
        let f = fake.lock().unwrap();
        let create = f
            .seen
            .iter()
            .find(|r| r.path.ends_with("experiments/create"))
            .unwrap();
        assert_eq!(create.person.as_deref(), Some("loamz-data"));
        assert_eq!(create.workspace.as_deref(), Some(ws.as_str()));
        let first = f
            .seen
            .iter()
            .find(|r| r.method == "POST" && r.path.ends_with("mlflow/workspaces"))
            .unwrap();
        assert_eq!(
            first.workspace, None,
            "a workspace is made without naming itself"
        );
        assert!(f.workspaces.contains(&ws));
    }
    // The creator is the owner there too.
    assert_eq!(
        roles_of(&fake, "ana"),
        vec![("experiment".into(), "7".into(), "MANAGE".into())]
    );

    // The workspace's admin (ana) holds `MLflow`'s admin role there, and Bob, who is only a member, does not.
    let holds_admin = |person: &str| {
        let f = fake.lock().unwrap();
        let admin = f
            .roles
            .iter()
            .find(|r| r.1 == "admin" && r.2 == ws)
            .unwrap()
            .0;
        f.assigned.contains(&(person.to_owned(), admin))
    };
    assert!(holds_admin("ana"));

    // Bob has nothing until the catalog says so.
    let session = format!("/api/v1/workspaces/{ws}/mlflow-ui/session");
    assert_eq!(s.post(&session, &bob(), json!({})).await.status, 200);
    assert_eq!(roles_of(&fake, "bob"), vec![], "no grant, no right");
    assert!(!holds_admin("bob"));
    let reader = s
        .put(
            &format!("/api/v1/workspaces/{ws}/securables/{schema}/grants"),
            &ana(),
            json!({"principal": "user:bob", "role": "reader"}),
        )
        .await;
    assert!(reader.status < 300, "{}", reader.text());
    assert_eq!(
        s.post(
            &format!("/api/v1/workspaces/{ws}/mlflow-ui/sync"),
            &bob(),
            json!({})
        )
        .await
        .status,
        204
    );
    assert_eq!(
        roles_of(&fake, "bob"),
        vec![("experiment".into(), "7".into(), "READ".into())]
    );
    // Taken away, it goes from MLflow too, at the next sync.
    assert!(
        s.delete(
            &format!("/api/v1/workspaces/{ws}/securables/{schema}/grants/user:bob"),
            &ana()
        )
        .await
        .status
            < 300
    );
    assert_eq!(
        s.post(
            &format!("/api/v1/workspaces/{ws}/mlflow-ui/sync"),
            &bob(),
            json!({})
        )
        .await
        .status,
        204
    );
    assert_eq!(roles_of(&fake, "bob"), vec![]);
    // Someone outside the workspace has no session and no role.
    assert_eq!(s.post(&session, &cy(), json!({})).await.status, 404);
    assert_eq!(roles_of(&fake, "cy"), vec![]);

    // The framed page, as Bob: his identity and the workspace, never the client's; MLflow's refusal is "not found"; its file paths are blanked.
    s.put(
        &format!("/api/v1/workspaces/{ws}/securables/{schema}/grants"),
        &ana(),
        json!({"principal": "user:bob", "role": "reader"}),
    )
    .await;
    let cookie = format!(
        "loamz_ml={}",
        crate::mlflow::ui_cookie_for(&s, &ws, &bob()).await
    );
    let host = format!("m-{ws}.data.test");
    let ui = |path: &'static str, method: &'static str| {
        let (s, cookie, host) = (&s, cookie.clone(), host.clone());
        async move {
            s.send_with_headers(
                method,
                path,
                None,
                Body::empty(),
                &[
                    ("x-forwarded-host", host.as_str()),
                    ("cookie", cookie.as_str()),
                    ("x-loamz-identity", "ana|1|00"),
                    ("x-mlflow-workspace", "someone-elses"),
                ],
            )
            .await
        }
    };
    let got = ui(
        "/mlflow-ui/ajax-api/2.0/mlflow/experiments/get?experiment_id=7",
        "GET",
    )
    .await;
    assert_eq!(got.status, 200, "{}", got.text());
    assert_eq!(got.json()["experiment"]["name"], "ai.main.churn");
    assert_eq!(got.json()["experiment"]["artifact_location"], "");
    {
        let f = fake.lock().unwrap();
        let sent = f
            .seen
            .iter()
            .rev()
            .find(|r| r.path.ends_with("experiments/get"))
            .unwrap();
        assert_eq!(
            sent.person.as_deref(),
            Some("bob"),
            "the person, not what the client claimed"
        );
        assert_eq!(sent.workspace.as_deref(), Some(ws.as_str()));
    }
    assert_eq!(
        ui(
            "/mlflow-ui/ajax-api/2.0/mlflow/experiments/get?experiment_id=99",
            "GET"
        )
        .await
        .status,
        404,
        "a refusal is not found"
    );

    // What it may never reach is never asked of MLflow.
    let before = fake.lock().unwrap().seen.len();
    for (path, method) in [
        ("/mlflow-ui/ajax-api/3.0/mlflow/assistant/config", "GET"),
        (
            "/mlflow-ui/ajax-api/3.0/mlflow/roles/list?workspace=x",
            "GET",
        ),
        ("/mlflow-ui/ajax-api/2.0/mlflow/users/create", "POST"),
        ("/mlflow-ui/ajax-api/3.0/mlflow/workspaces", "POST"),
        ("/mlflow-ui/ajax-api/3.0/mlflow/ui-telemetry", "GET"),
    ] {
        assert_eq!(ui(path, method).await.status, 404, "{path}");
    }
    assert_eq!(
        fake.lock().unwrap().seen.len(),
        before,
        "none of them reached MLflow"
    );
    assert!(
        count(&fake, "POST", "users/create") > 0,
        "only this server makes people there"
    );
}

macro_rules! native {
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

native!(native_mlflow_is_spoken_to_signed_and_roles_follow_the_catalog);
