//! Skills and MCP server registries (`ai/mlflow/skills.rs`, `mcp_servers.rs`), tested against an in-memory fake `MLflow` on both `SQLite` and Postgres.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::too_many_lines)]

use crate::common;

use std::sync::{Arc, Mutex};

use axum::{
    Json, Router,
    body::Bytes,
    extract::{Path, State},
    http::HeaderMap,
    routing::{delete, get, post},
};
use common::{Server, ana, bob, fresh_db};
use serde_json::{Value, json};

#[derive(Default)]
struct Fake {
    skills: Vec<Value>,
    skill_versions: Vec<Value>,
    mcp_servers: Vec<Value>,
    mcp_versions: Vec<Value>,
    mcp_endpoints: Vec<Value>,
    seen: Vec<(String, Value)>,
}

type Shared = Arc<Mutex<Fake>>;

fn note(f: &Shared, what: &str, body: &Value) {
    f.lock().unwrap().seen.push((what.into(), body.clone()));
}

async fn start() -> (String, Shared) {
    let fake: Shared = Arc::default();
    let router = Router::new()
        .route("/version", get(|| async { "3.18.0" }))
        // Skills API
        .route(
            "/api/3.0/mlflow/skills",
            post(|State(f): State<Shared>, Json(b): Json<Value>| async move {
                note(&f, "skills/create", &b);
                let mut f = f.lock().unwrap();
                let s = json!({
                    "name": b["name"],
                    "description": b["description"],
                    "latest_version": 0,
                    "tags": {},
                    "aliases": [],
                });
                f.skills.push(s.clone());
                Json(s)
            })
            .get(|State(f): State<Shared>| async move {
                let f = f.lock().unwrap();
                Json(json!({"skills": f.skills}))
            }),
        )
        .route(
            "/api/3.0/mlflow/skills/bulk-register",
            post(|State(f): State<Shared>, Json(b): Json<Value>| async move {
                note(&f, "skills/bulk-register", &b);
                let mut f = f.lock().unwrap();
                let mut vers = Vec::new();
                for item in b["skills"].as_array().cloned().unwrap_or_default() {
                    let name = item["name"].clone();
                    if !f.skills.iter().any(|s| s["name"] == name) {
                        f.skills.push(json!({"name": name, "latest_version": 1, "tags": {}, "aliases": []}));
                    }
                    let v = json!({"name": name, "version": 1, "status": "active", "tags": {}, "aliases": []});
                    f.skill_versions.push(v.clone());
                    vers.push(v);
                }
                Json(json!({"skill_versions": vers}))
            }),
        )
        .route(
            "/api/3.0/mlflow/skills/{name}",
            get(|State(f): State<Shared>, Path(name): Path<String>| async move {
                let f = f.lock().unwrap();
                let s = f.skills.iter().find(|s| s["name"] == name).cloned().unwrap_or_else(|| json!({"name": name}));
                Json(s)
            })
            .patch(|State(f): State<Shared>, Path(name): Path<String>, Json(b): Json<Value>| async move {
                note(&f, "skills/update", &b);
                Json(json!({"name": name, "description": b["description"]}))
            })
            .delete(|State(f): State<Shared>, Path(name): Path<String>| async move {
                let mut f = f.lock().unwrap();
                f.skills.retain(|s| s["name"] != name);
                Json(json!({}))
            }),
        )
        .route(
            "/api/3.0/mlflow/skills/{name}/versions",
            post(|State(f): State<Shared>, Path(name): Path<String>, headers: HeaderMap, body: Bytes| async move {
                let ct = headers.get("content-type").and_then(|v| v.to_str().ok()).unwrap_or("");
                note(&f, "skills/versions/create", &json!({"name": name, "content_type": ct, "len": body.len()}));
                let mut f = f.lock().unwrap();
                let v = json!({"name": name, "version": 1, "status": "active", "tags": {}, "aliases": []});
                f.skill_versions.push(v.clone());
                Json(v)
            })
            .get(|State(f): State<Shared>, Path(name): Path<String>| async move {
                let f = f.lock().unwrap();
                let vers: Vec<_> = f.skill_versions.iter().filter(|v| v["name"] == name).cloned().collect();
                Json(json!({"skill_versions": vers}))
            }),
        )
        .route(
            "/api/3.0/mlflow/skills/{name}/versions/{ver}",
            get(|Path((name, ver)): Path<(String, String)>| async move {
                Json(json!({"name": name, "version": ver.parse::<i64>().unwrap_or(1), "status": "active"}))
            })
            .patch(|Path((name, ver)): Path<(String, String)>, Json(b): Json<Value>| async move {
                Json(json!({"name": name, "version": ver.parse::<i64>().unwrap_or(1), "status": b["status"]}))
            })
            .delete(|| async { Json(json!({})) }),
        )
        .route(
            "/api/3.0/mlflow/skills/{name}/aliases",
            post(|| async { Json(json!({})) }),
        )
        .route(
            "/api/3.0/mlflow/skills/{name}/aliases/{alias}",
            get(|Path((name, _alias)): Path<(String, String)>| async move {
                Json(json!({"name": name, "version": 1, "status": "active"}))
            })
            .delete(|| async { Json(json!({})) }),
        )
        .route("/api/3.0/mlflow/skills/{name}/tags", post(|| async { Json(json!({})) }))
        .route("/api/3.0/mlflow/skills/{name}/tags/{key}", delete(|| async { Json(json!({})) }))
        .route("/api/3.0/mlflow/skills/{name}/versions/{ver}/tags", post(|| async { Json(json!({})) }))
        .route("/api/3.0/mlflow/skills/{name}/versions/{ver}/tags/{key}", delete(|| async { Json(json!({})) }))
        // MCP servers API
        .route(
            "/api/3.0/mlflow/mcp-servers",
            post(|State(f): State<Shared>, Json(b): Json<Value>| async move {
                note(&f, "mcp/create", &b);
                let mut f = f.lock().unwrap();
                let s = json!({"name": b["name"], "description": b["description"], "status": "active"});
                f.mcp_servers.push(s.clone());
                Json(s)
            })
            .get(|State(f): State<Shared>| async move {
                let f = f.lock().unwrap();
                Json(json!({"mcp_servers": f.mcp_servers}))
            }),
        )
        .route(
            "/api/3.0/mlflow/mcp-servers/endpoints",
            get(|State(f): State<Shared>| async move {
                let f = f.lock().unwrap();
                Json(json!({"mcp_access_endpoints": f.mcp_endpoints}))
            }),
        )
        .route(
            "/api/3.0/mlflow/mcp-servers/{ns}/{slug}",
            get(|State(f): State<Shared>, Path((ns, slug)): Path<(String, String)>| async move {
                let name = format!("{ns}/{slug}");
                let f = f.lock().unwrap();
                let s = f.mcp_servers.iter().find(|s| s["name"] == name).cloned().unwrap_or_else(|| json!({"name": name}));
                Json(s)
            })
            .patch(|Path((ns, slug)): Path<(String, String)>, Json(b): Json<Value>| async move {
                Json(json!({"name": format!("{ns}/{slug}"), "description": b["description"]}))
            })
            .delete(|State(f): State<Shared>, Path((ns, slug)): Path<(String, String)>| async move {
                let name = format!("{ns}/{slug}");
                let mut f = f.lock().unwrap();
                f.mcp_servers.retain(|s| s["name"] != name);
                Json(json!({}))
            }),
        )
        .route(
            "/api/3.0/mlflow/mcp-servers/{ns}/{slug}/versions",
            post(|State(f): State<Shared>, Path((ns, slug)): Path<(String, String)>, Json(b): Json<Value>| async move {
                let name = format!("{ns}/{slug}");
                let mut f = f.lock().unwrap();
                let v = json!({"name": name, "version": "1.0.0", "status": b["status"]});
                f.mcp_versions.push(v.clone());
                Json(v)
            })
            .get(|State(f): State<Shared>, Path((ns, slug)): Path<(String, String)>| async move {
                let name = format!("{ns}/{slug}");
                let f = f.lock().unwrap();
                let vers: Vec<_> = f.mcp_versions.iter().filter(|v| v["name"] == name).cloned().collect();
                Json(json!({"mcp_server_versions": vers}))
            }),
        )
        .route(
            "/api/3.0/mlflow/mcp-servers/{ns}/{slug}/versions/{ver}",
            get(|Path((ns, slug, ver)): Path<(String, String, String)>| async move {
                Json(json!({"name": format!("{ns}/{slug}"), "version": ver}))
            })
            .patch(|Path((ns, slug, ver)): Path<(String, String, String)>, Json(b): Json<Value>| async move {
                Json(json!({"name": format!("{ns}/{slug}"), "version": ver, "status": b["status"]}))
            })
            .delete(|| async { Json(json!({})) }),
        )
        .route(
            "/api/3.0/mlflow/mcp-servers/{ns}/{slug}/endpoints",
            post(|State(f): State<Shared>, Path((ns, slug)): Path<(String, String)>, Json(b): Json<Value>| async move {
                let name = format!("{ns}/{slug}");
                let mut f = f.lock().unwrap();
                let ep = json!({"id": "ep-1", "server_name": name, "url": b["url"], "transport_type": b["transport_type"]});
                f.mcp_endpoints.push(ep.clone());
                Json(ep)
            })
            .get(|State(f): State<Shared>, Path((ns, slug)): Path<(String, String)>| async move {
                let name = format!("{ns}/{slug}");
                let f = f.lock().unwrap();
                let eps: Vec<_> = f.mcp_endpoints.iter().filter(|e| e["server_name"] == name).cloned().collect();
                Json(json!({"mcp_access_endpoints": eps}))
            }),
        )
        .route(
            "/api/3.0/mlflow/mcp-servers/{ns}/{slug}/endpoints/{id}",
            get(|Path((ns, slug, id)): Path<(String, String, String)>| async move {
                Json(json!({"id": id, "server_name": format!("{ns}/{slug}")}))
            })
            .patch(|Path((ns, slug, id)): Path<(String, String, String)>, Json(b): Json<Value>| async move {
                Json(json!({"id": id, "server_name": format!("{ns}/{slug}"), "url": b["url"]}))
            })
            .delete(|| async { Json(json!({})) }),
        )
        .route("/api/3.0/mlflow/mcp-servers/{ns}/{slug}/aliases", post(|| async { Json(json!({})) }))
        .route(
            "/api/3.0/mlflow/mcp-servers/{ns}/{slug}/aliases/{alias}",
            get(|Path((ns, slug, _alias)): Path<(String, String, String)>| async move {
                Json(json!({"name": format!("{ns}/{slug}"), "version": "1.0.0"}))
            })
            .delete(|| async { Json(json!({})) }),
        )
        .route("/api/3.0/mlflow/mcp-servers/{ns}/{slug}/tags", post(|| async { Json(json!({})) }))
        .route("/api/3.0/mlflow/mcp-servers/{ns}/{slug}/tags/{key}", delete(|| async { Json(json!({})) }))
        .route("/api/3.0/mlflow/mcp-servers/{ns}/{slug}/versions/{ver}/tags", post(|| async { Json(json!({})) }))
        .route("/api/3.0/mlflow/mcp-servers/{ns}/{slug}/versions/{ver}/tags/{key}", delete(|| async { Json(json!({})) }))
        .with_state(fake.clone());

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        let _ = axum::serve(listener, router).await;
    });
    (format!("http://127.0.0.1:{port}"), fake)
}

async fn setup_ws(s: &Server) -> (String, String, String, String) {
    let ws_id = s.acme().await;
    s.assign(&ws_id, &[&bob()]).await;
    let cat_id = s.make(&ws_id, &ana(), "catalog", "", "main").await;
    let sch_id = s.make(&ws_id, &ana(), "schema", &cat_id, "default").await;
    ("org-acme".into(), ws_id, cat_id, sch_id)
}

async fn skills_routes_authz_and_narrowing(s: Server, _fake: Shared) {
    let (_, ws, _, _) = setup_ws(&s).await;
    let base = format!("/api/v1/workspaces/{ws}/mlflow/api/3.0/mlflow/skills");

    // bob cannot create skill
    assert_eq!(
        s.post(&base, &bob(), json!({"name": "main.default.helper"}))
            .await
            .status,
        404
    );

    // ana creates skill
    let created = s
        .post(
            &base,
            &ana(),
            json!({"name": "main.default.helper", "description": "d"}),
        )
        .await;
    assert_eq!(created.status, 200);
    assert_eq!(created.json()["name"], "main.default.helper");

    // bob cannot see it via get or search
    assert_eq!(
        s.get(&format!("{base}/main.default.helper"), &bob())
            .await
            .status,
        404
    );
    let bob_search = s.get(&base, &bob()).await;
    assert_eq!(bob_search.status, 200);
    assert_eq!(bob_search.json()["skills"].as_array().unwrap().len(), 0);

    // ana sees it in search
    let ana_search = s.get(&base, &ana()).await;
    assert_eq!(ana_search.status, 200);
    assert_eq!(ana_search.json()["skills"].as_array().unwrap().len(), 1);

    // versions, aliases, tags
    assert_eq!(
        s.post(
            &format!("{base}/main.default.helper/versions"),
            &ana(),
            json!({"source_type": "git", "source": "https://example.com/repo"})
        )
        .await
        .status,
        200
    );
    assert_eq!(
        s.get(&format!("{base}/main.default.helper/versions"), &ana())
            .await
            .status,
        200
    );
    assert_eq!(
        s.get(&format!("{base}/main.default.helper/versions/1"), &ana())
            .await
            .status,
        200
    );
    // PATCH version is refused (404): a written skill version is never changed
    assert_eq!(
        s.call(
            "PATCH",
            &format!("{base}/main.default.helper/versions/1"),
            &ana(),
            Some(json!({"status": "active"}))
        )
        .await
        .status,
        404
    );
    // unknown fields in skill body are refused (400)
    assert_eq!(
        s.post(
            &base,
            &ana(),
            json!({"name": "main.default.bad_extra", "extra": 1})
        )
        .await
        .status,
        400
    );
    assert_eq!(
        s.post(
            &format!("{base}/main.default.helper/aliases"),
            &ana(),
            json!({"alias": "prod", "version": 1})
        )
        .await
        .status,
        200
    );
    assert_eq!(
        s.get(&format!("{base}/main.default.helper/aliases/prod"), &ana())
            .await
            .status,
        200
    );
    assert_eq!(
        s.post(
            &format!("{base}/main.default.helper/tags"),
            &ana(),
            json!({"key": "k", "value": "v"})
        )
        .await
        .status,
        200
    );
    assert_eq!(
        s.post(
            &format!("{base}/main.default.helper/versions/1/tags"),
            &ana(),
            json!({"key": "k", "value": "v"})
        )
        .await
        .status,
        200
    );
    assert_eq!(
        s.delete(
            &format!("{base}/main.default.helper/versions/1/tags/k"),
            &ana()
        )
        .await
        .status,
        200
    );
    assert_eq!(
        s.delete(&format!("{base}/main.default.helper/tags/k"), &ana())
            .await
            .status,
        200
    );
    assert_eq!(
        s.delete(&format!("{base}/main.default.helper/aliases/prod"), &ana())
            .await
            .status,
        200
    );
    assert_eq!(
        s.delete(&format!("{base}/main.default.helper/versions/1"), &ana())
            .await
            .status,
        200
    );

    // bulk-register
    let bulk = s.post(&format!("{base}/bulk-register"), &ana(), json!({"skills": [{"name": "main.default.bulk_one", "source_type": "git", "source": "https://example.com/r"}]})).await;
    assert_eq!(bulk.status, 200);

    // delegated agent narrowing: an agent acting for ana without a grant on the skill gets 404
    let agent = ana()
        .via_client("loamz-agents")
        .acting_as("agent-no-access");
    assert_eq!(
        s.get(&format!("{base}/main.default.helper"), &agent)
            .await
            .status,
        404
    );

    // job token narrowing (Scope): a job scoped to a volume cannot read the skill
    let (_, ws_id_for_job, _, sch_id) = (&(), &ws, &(), "");
    let _ = (ws_id_for_job, sch_id);
    let vol_id = s
        .post(
            &format!("/api/v1/workspaces/{ws}/securables"),
            &ana(),
            json!({"kind": "volume", "parent_id": s.get(&format!("/api/v1/workspaces/{ws}/securables"), &ana()).await.json()["items"][0]["id"], "name": "jobvol"}),
        )
        .await;
    if vol_id.status == 201 {
        let vid = vol_id.json()["id"].as_str().unwrap().to_owned();
        let ct = s
            .post(
                &format!("/api/v1/workspaces/{ws}/compute"),
                &ana(),
                json!({"name": "w1"}),
            )
            .await;
        let sec = ct.json()["secret"].as_str().unwrap().to_owned();
        let _ = s
            .post(
                &format!("/api/v1/workspaces/{ws}/runs"),
                &ana(),
                json!({"script": "print(1)", "reads": [vid], "output": vid, "table_writes": [], "timeout_s": 30}),
            )
            .await;
        let leased = s
            .send(
                "POST",
                "/api/v1/agent/lease?wait_s=0",
                Some(&sec),
                axum::body::Body::empty(),
            )
            .await;
        if leased.status == 200 {
            let job_tok = leased.json()["token"].as_str().unwrap().to_owned();
            assert_eq!(
                s.send(
                    "GET",
                    &format!("{base}/main.default.helper"),
                    Some(&job_tok),
                    axum::body::Body::empty()
                )
                .await
                .status,
                404
            );
        }
    }

    // audit rows were written for skill mutations
    let audit_n: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit WHERE action IN ('mlflow.skill.create','mlflow.skill.version.create','mlflow.skill.alias.set','mlflow.skill.tag.set','mlflow.skill.bulk_register')",
    )
    .fetch_one(s.app.db.pool())
    .await
    .unwrap();
    assert!(audit_n >= 5, "expected skill audit rows, got {audit_n}");

    // delete
    assert_eq!(
        s.delete(&format!("{base}/main.default.helper"), &bob())
            .await
            .status,
        404
    );
    assert_eq!(
        s.delete(&format!("{base}/main.default.helper"), &ana())
            .await
            .status,
        200
    );
    assert_eq!(
        s.get(&format!("{base}/main.default.helper"), &ana())
            .await
            .status,
        404
    );
}

async fn mcp_servers_guards_and_data_mcp(s: Server, _fake: Shared) {
    let (_, ws, _, _) = setup_ws(&s).await;
    let base = format!("/api/v1/workspaces/{ws}/mlflow/api/3.0/mlflow/mcp-servers");

    // Data MCP server appears automatically without registering
    let list = s.get(&base, &bob()).await;
    assert_eq!(list.status, 200);
    let items = list.json()["mcp_servers"].as_array().unwrap().clone();
    assert!(items.iter().any(|m| m["name"] == "loamz.data/mcp"));
    let got_data = s.get(&format!("{base}/loamz.data/mcp"), &bob()).await;
    assert_eq!(got_data.status, 200);
    assert_eq!(
        got_data.json()["access_endpoints"][0]["url"],
        format!("/api/v1/workspaces/{ws}/mcp")
    );
    assert_eq!(
        s.delete(&format!("{base}/loamz.data/mcp"), &ana())
            .await
            .status,
        400
    );

    // Refuses credentials and server-side fetch
    assert_eq!(
        s.post(
            &base,
            &ana(),
            json!({"name": "main.default/bad", "headers": {"Authorization": "Bearer x"}})
        )
        .await
        .status,
        400
    );
    assert_eq!(
        s.post(
            &base,
            &ana(),
            json!({"name": "main.default/bad", "token": "secret"})
        )
        .await
        .status,
        400
    );
    assert_eq!(
        s.post(
            &base,
            &ana(),
            json!({"name": "main.default/bad", "register_from_url": true})
        )
        .await
        .status,
        400
    );
    assert_eq!(
        s.post(
            &format!("{base}/register-from-url"),
            &ana(),
            json!({"url": "http://169.254.169.254"})
        )
        .await
        .status,
        404
    );

    // ana creates MCP server; bob cannot see it
    let created = s
        .post(
            &base,
            &ana(),
            json!({"name": "main.default/tools_srv", "description": "d"}),
        )
        .await;
    assert_eq!(created.status, 200);
    assert_eq!(created.json()["name"], "main.default/tools_srv");
    assert_eq!(
        s.get(&format!("{base}/main.default/tools_srv"), &bob())
            .await
            .status,
        404
    );

    // Refuses unknown fields and server_json.server envelope
    assert_eq!(
        s.post(
            &base,
            &ana(),
            json!({"name": "main.default/bad", "unknown_field": true})
        )
        .await
        .status,
        400
    );
    assert_eq!(
        s.post(
            &format!("{base}/main.default/tools_srv/versions"),
            &ana(),
            json!({"server_json": {"server": {"name": "main.default/tools_srv", "version": "1.0.0"}}})
        )
        .await
        .status,
        400
    );

    // versions, endpoints, aliases, tags
    assert_eq!(
        s.post(
            &format!("{base}/main.default/tools_srv/versions"),
            &ana(),
            json!({"server_json": {"name": "main.default/tools_srv", "version": "1.0.0"}, "status": "active"})
        )
        .await
        .status,
        200
    );
    // PATCH version is refused (404)
    assert_eq!(
        s.call(
            "PATCH",
            &format!("{base}/main.default/tools_srv/versions/1.0.0"),
            &ana(),
            Some(json!({"status": "active"}))
        )
        .await
        .status,
        404
    );
    assert_eq!(
        s.post(
            &format!("{base}/main.default/tools_srv/endpoints"),
            &ana(),
            json!({"url": "https://mcp.example.com", "transport_type": "streamable-http"})
        )
        .await
        .status,
        200
    );
    assert_eq!(
        s.get(&format!("{base}/main.default/tools_srv/endpoints"), &ana())
            .await
            .status,
        200
    );
    assert_eq!(
        s.get(&format!("{base}/endpoints"), &ana()).await.status,
        200
    );
    assert_eq!(
        s.post(
            &format!("{base}/main.default/tools_srv/aliases"),
            &ana(),
            json!({"alias": "prod", "version": "1.0.0"})
        )
        .await
        .status,
        200
    );
    assert_eq!(
        s.get(
            &format!("{base}/main.default/tools_srv/aliases/prod"),
            &ana()
        )
        .await
        .status,
        200
    );
    // audit rows were written for MCP server mutations
    let mcp_audit_n: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit WHERE action IN ('mlflow.mcp_server.create','mlflow.mcp_server.version.create','mlflow.mcp_server.endpoint.create','mlflow.mcp_server.alias.set')",
    )
    .fetch_one(s.app.db.pool())
    .await
    .unwrap();
    assert_eq!(mcp_audit_n, 4);

    assert_eq!(
        s.delete(&format!("{base}/main.default/tools_srv"), &ana())
            .await
            .status,
        200
    );
    assert_eq!(
        s.get(&format!("{base}/main.default/tools_srv"), &ana())
            .await
            .status,
        404
    );
}

macro_rules! with_fake {
    ($name:ident) => {
        mod $name {
            use super::*;
            #[tokio::test]
            async fn sqlite() {
                let (url, fake) = start().await;
                super::$name(
                    common::server_with_mlflow(fresh_db(false).await, url).await,
                    fake,
                )
                .await;
            }
            #[tokio::test]
            #[ignore = "needs LOAMZ_TEST_POSTGRES_URL"]
            async fn postgres() {
                let (url, fake) = start().await;
                super::$name(
                    common::server_with_mlflow(fresh_db(true).await, url).await,
                    fake,
                )
                .await;
            }
        }
    };
}

with_fake!(skills_routes_authz_and_narrowing);
with_fake!(mcp_servers_guards_and_data_mcp);
