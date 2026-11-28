//! The `MLflow` gateway (proposal 0008), against a fake upstream `MLflow` that records what it was asked. What matters here is what the
//! gateway lets through and what it keeps back: the upstream is never reachable except through the grants of the caller.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::too_many_lines)]

use crate::common;

use std::sync::{Arc, Mutex};

use axum::{
    Json, Router,
    extract::{Query, State},
    routing::{get, post},
};
use common::{RIVAL, Server, Who, ana, bob, cy, fresh_db, person};
use serde_json::{Value, json};
use sqlx::Row;

/// A stand-in for an `MLflow` server: it keeps experiments and runs in memory and remembers every request it receives.
#[derive(Default)]
struct Fake {
    experiments: Vec<(String, String, bool)>,
    runs: Vec<(String, String, Value)>,
    seen: Vec<(String, Value)>,
    traces: Vec<Value>,
    keeps_content: bool,
    /// What the OTLP endpoint was sent: the experiment header and the bytes.
    spans: Vec<(String, Vec<u8>)>,
}

type Shared = Arc<Mutex<Fake>>;

async fn start() -> (String, Shared) {
    let fake: Shared = Arc::default();
    let router = Router::new()
        .route("/version", get(|| async { "3.18.0" }))
        .route(
            "/api/3.0/mlflow/server-info",
            get(|| async { Json(json!({"store_type": "SqlStore", "features_enabled": {"gateway": true}})) }),
        )
        .route(
            "/",
            get(|| async {
                axum::response::Html("<!doctype html><html><head><title>MLflow</title></head><body><div id=\"root\"></div></body></html>")
            }),
        )
        .route(
            "/static-files/static/js/main.js",
            get(|| async { ([("content-type", "application/javascript")], "console.log(1)") }),
        )
        .route(
            "/api/2.0/mlflow/experiments/create",
            post(|State(f): State<Shared>, Json(b): Json<Value>| async move {
                let mut f = f.lock().unwrap();
                f.seen.push(("experiments/create".into(), b.clone()));
                let id = (f.experiments.len() + 1).to_string();
                f.experiments.push((id.clone(), b["name"].as_str().unwrap().to_owned(), true));
                Json(json!({"experiment_id": id}))
            }),
        )
        .route(
            "/api/2.0/mlflow/experiments/get",
            get(|State(f): State<Shared>, Query(q): Query<std::collections::HashMap<String, String>>| async move {
                let f = f.lock().unwrap();
                let id = &q["experiment_id"];
                let e = f.experiments.iter().find(|e| &e.0 == id).unwrap();
                let tags = if f.keeps_content { json!([{"key": "loamz.trace_content", "value": "true"}]) } else { json!([]) };
                Json(json!({"experiment": {"experiment_id": e.0, "name": e.1, "lifecycle_stage": "active", "tags": tags}}))
            }),
        )
        .route(
            "/api/2.0/mlflow/experiments/get-by-name",
            get(|State(f): State<Shared>, Query(q): Query<std::collections::HashMap<String, String>>| async move {
                let f = f.lock().unwrap();
                let e = f.experiments.iter().find(|e| e.1 == q["experiment_name"]).unwrap();
                Json(json!({"experiment": {"experiment_id": e.0, "name": e.1, "lifecycle_stage": "active"}}))
            }),
        )
        .route(
            "/api/2.0/mlflow/experiments/search",
            post(|State(f): State<Shared>, Json(b): Json<Value>| async move {
                let mut f = f.lock().unwrap();
                f.seen.push(("experiments/search".into(), b.clone()));
                let prefix = b["filter"].as_str().unwrap().trim_start_matches("name LIKE '").trim_end_matches("%'").to_owned();
                let all: Vec<Value> = f
                    .experiments
                    .iter()
                    .filter(|e| e.1.starts_with(&prefix))
                    .map(|e| json!({"experiment_id": e.0, "name": e.1, "lifecycle_stage": "active"}))
                    .collect();
                Json(json!({"experiments": all}))
            }),
        )
        .route(
            "/api/2.0/mlflow/runs/delete",
            post(|State(f): State<Shared>, Json(b): Json<Value>| async move {
                f.lock().unwrap().seen.push(("runs/delete".into(), b));
                Json(json!({}))
            }),
        )
        .route(
            "/api/2.0/mlflow/experiments/update",
            post(|State(f): State<Shared>, Json(b): Json<Value>| async move {
                f.lock().unwrap().seen.push(("experiments/update".into(), b));
                Json(json!({}))
            }),
        )
        .route(
            "/api/2.0/mlflow/experiments/delete",
            post(|State(f): State<Shared>, Json(b): Json<Value>| async move {
                f.lock().unwrap().seen.push(("experiments/delete".into(), b));
                Json(json!({}))
            }),
        )
        .route(
            "/api/2.0/mlflow/runs/create",
            post(|State(f): State<Shared>, Json(b): Json<Value>| async move {
                let mut f = f.lock().unwrap();
                f.seen.push(("runs/create".into(), b.clone()));
                let id = format!("run{:030}", f.runs.len() + 1);
                f.runs.push((id.clone(), b["experiment_id"].as_str().unwrap().to_owned(), b.clone()));
                Json(json!({"run": {"info": {"run_id": id, "experiment_id": b["experiment_id"], "user_id": b["user_id"]}}}))
            }),
        )
        .route(
            "/api/2.0/mlflow/runs/get",
            get(|State(f): State<Shared>, Query(q): Query<std::collections::HashMap<String, String>>| async move {
                let f = f.lock().unwrap();
                let r = f.runs.iter().find(|r| r.0 == q["run_id"]).unwrap();
                Json(json!({"run": {"info": {"run_id": r.0, "experiment_id": r.1}}}))
            }),
        )
        .route(
            "/graphql",
            post(|State(f): State<Shared>, Json(b): Json<Value>| async move {
                let mut f = f.lock().unwrap();
                f.seen.push(("graphql".into(), b.clone()));
                let (id, name) = if b["operationName"] == "GetRun" {
                    let run = b["variables"]["data"]["runId"].as_str().unwrap();
                    let exp = &f.runs.iter().find(|r| r.0 == run).unwrap().1;
                    (exp.clone(), f.experiments.iter().find(|e| &e.0 == exp).unwrap().1.clone())
                } else {
                    let id = b["variables"]["input"]["experimentId"].as_str().unwrap().to_owned();
                    let name = f.experiments.iter().find(|e| e.0 == id).unwrap().1.clone();
                    (id, name)
                };
                Json(json!({"data": {"mlflowGetExperiment": {"experiment": {"experimentId": id, "name": name, "artifactLocation": "/srv/mlflow/internal"}}}}))
            }),
        )
        .route(
            "/api/2.0/mlflow/runs/log-batch",
            post(|State(f): State<Shared>, Json(b): Json<Value>| async move {
                f.lock().unwrap().seen.push(("runs/log-batch".into(), b));
                Json(json!({}))
            }),
        )
        .route(
            "/api/2.0/mlflow/runs/search",
            post(|State(f): State<Shared>, Json(b): Json<Value>| async move {
                f.lock().unwrap().seen.push(("runs/search".into(), b));
                Json(json!({"runs": []}))
            }),
        )
        .route(
            "/v1/traces",
            post(|State(f): State<Shared>, h: axum::http::HeaderMap, b: axum::body::Bytes| async move {
                let e = h["x-mlflow-experiment-id"].to_str().unwrap().to_owned();
                f.lock().unwrap().spans.push((e, b.to_vec()));
                ""
            }),
        )
        .route(
            "/api/3.0/mlflow/traces",
            post(|State(f): State<Shared>, Json(b): Json<Value>| async move {
                let mut f = f.lock().unwrap();
                f.seen.push(("traces/create".into(), b.clone()));
                f.traces.push(b["trace"]["trace_info"].clone());
                Json(b)
            }),
        )
        .route(
            "/api/3.0/mlflow/traces/{id}/assessments",
            post(|State(f): State<Shared>, Json(b): Json<Value>| async move {
                f.lock().unwrap().seen.push(("traces/assessment".into(), b.clone()));
                Json(b)
            }),
        )
        .route(
            "/api/3.0/mlflow/traces/get",
            get(|State(f): State<Shared>, Query(q): Query<std::collections::HashMap<String, String>>| async move {
                let f = f.lock().unwrap();
                let t = f.traces.iter().find(|t| t["trace_id"] == q["trace_id"]).cloned().unwrap_or(Value::Null);
                Json(json!({"trace": {"trace_info": t}}))
            }),
        )
        .route(
            "/api/3.0/mlflow/traces/search",
            post(|State(f): State<Shared>, Json(b): Json<Value>| async move {
                let mut f = f.lock().unwrap();
                f.seen.push(("traces/search".into(), b.clone()));
                let wanted: Vec<Value> = b["locations"].as_array().unwrap().iter().map(|l| l["mlflow_experiment"]["experiment_id"].clone()).collect();
                let all: Vec<Value> = f.traces.iter().filter(|t| wanted.contains(&t["trace_location"]["mlflow_experiment"]["experiment_id"])).cloned().collect();
                Json(json!({"traces": all, "next_page_token": "more"}))
            }),
        )
        .route(
            "/api/2.0/mlflow/traces/delete-traces",
            post(|State(f): State<Shared>, Json(b): Json<Value>| async move {
                let mut f = f.lock().unwrap();
                f.seen.push(("traces/delete".into(), b.clone()));
                let gone = b["request_ids"].clone();
                f.traces.retain(|t| !gone.as_array().unwrap().contains(&t["trace_id"]));
                Json(json!({"traces_deleted": 1}))
            }),
        )
        .with_state(fake.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    (url, fake)
}

fn calls(f: &Shared, name: &str) -> Vec<Value> {
    f.lock()
        .unwrap()
        .seen
        .iter()
        .filter(|(n, _)| n == name)
        .map(|(_, b)| b.clone())
        .collect()
}

struct Lab {
    ws: String,
    schema: String,
    base: String,
}

impl Lab {
    fn url(&self, path: &str) -> String {
        format!("{}/{path}", self.base)
    }
}

async fn lab(s: &Server) -> Lab {
    let ws = s.acme().await;
    s.assign(&ws, &[&bob()]).await;
    let catalog = s.make(&ws, &ana(), "catalog", "", "ai").await;
    let schema = s.make(&ws, &ana(), "schema", &catalog, "main").await;
    Lab {
        base: format!("/api/v1/workspaces/{ws}/mlflow"),
        ws,
        schema,
    }
}

fn mlflow_error(r: &common::Reply, status: u16, code: &str) {
    assert_eq!(r.status, status, "{}", r.text());
    assert_eq!(r.json()["error_code"], code, "{}", r.text());
}

#[allow(clippy::too_many_lines)]
async fn the_gateway_decides_for_every_request(s: Server, fake: Shared) {
    let l = lab(&s).await;
    let create = l.url("api/2.0/mlflow/experiments/create");
    // Made by someone with CREATE_EXPERIMENT (the catalog's owner), named like a table; the upstream name is kept apart per workspace.
    let made = s
        .post(&create, &ana(), json!({"name": "ai.main.churn"}))
        .await;
    assert_eq!(made.status, 200, "{}", made.text());
    let exp = made.json()["experiment_id"].as_str().unwrap().to_owned();
    let upstream = &calls(&fake, "experiments/create")[0];
    assert_eq!(upstream["name"], format!("{}.ai.main.churn", l.ws));
    assert!(upstream.get("artifact_location").is_none());
    // It is a catalog object now, in its schema.
    let listed = s
        .get(
            &format!(
                "/api/v1/workspaces/{}/securables?parent_id={}",
                l.ws, l.schema
            ),
            &ana(),
        )
        .await;
    assert!(
        listed.json()["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["kind"] == "experiment" && i["name"] == "churn")
    );

    // What is not a good experiment is refused before MLflow hears of it.
    for body in [
        json!({"name": "churn"}),
        json!({"name": "ai.main.Churn"}),
        json!({"name": "ai.main.other", "artifact_location": "s3://elsewhere/x"}),
        json!({"name": "nowhere.main.x"}),
    ] {
        let r = s.post(&create, &ana(), body.clone()).await;
        assert!(r.status == 400 || r.status == 404, "{body}: {}", r.text());
        assert!(
            r.json()["error_code"].is_string(),
            "errors are in MLflow's shape: {}",
            r.text()
        );
    }
    mlflow_error(
        &s.post(&create, &ana(), json!({"name": "ai.main.churn"}))
            .await,
        400,
        "RESOURCE_ALREADY_EXISTS",
    );
    assert_eq!(
        calls(&fake, "experiments/create").len(),
        1,
        "nothing refused reached MLflow"
    );

    // A run, and the person it is for: the client's idea of who it is does not count.
    let run = s
        .post(
            &l.url("api/2.0/mlflow/runs/create"),
            &ana(),
            json!({"experiment_id": exp, "user_id": "someone-else"}),
        )
        .await;
    assert_eq!(run.status, 200, "{}", run.text());
    let run_id = run.json()["run"]["info"]["run_id"]
        .as_str()
        .unwrap()
        .to_owned();
    let sent = &calls(&fake, "runs/create")[0];
    assert_ne!(sent["user_id"], "someone-else");
    assert_eq!(sent["user_id"], run.json()["run"]["info"]["user_id"]);

    // Bob has been given nothing: to him none of it is there, by id, by name, in a search, or through a run.
    let by_id = format!(
        "{}?experiment_id={exp}",
        l.url("api/2.0/mlflow/experiments/get")
    );
    let by_name = format!(
        "{}?experiment_name=ai.main.churn",
        l.url("api/2.0/mlflow/experiments/get-by-name")
    );
    let run_get = format!("{}?run_id={run_id}", l.url("api/2.0/mlflow/runs/get"));
    mlflow_error(&s.get(&by_id, &bob()).await, 404, "RESOURCE_DOES_NOT_EXIST");
    mlflow_error(
        &s.get(&by_name, &bob()).await,
        404,
        "RESOURCE_DOES_NOT_EXIST",
    );
    mlflow_error(
        &s.get(&run_get, &bob()).await,
        404,
        "RESOURCE_DOES_NOT_EXIST",
    );
    let search = s
        .post(
            &l.url("api/2.0/mlflow/experiments/search"),
            &bob(),
            json!({"max_results": 10}),
        )
        .await;
    assert_eq!(search.json(), json!({"experiments": []}));
    mlflow_error(
        &s.post(
            &l.url("api/2.0/mlflow/runs/create"),
            &bob(),
            json!({"experiment_id": exp}),
        )
        .await,
        404,
        "RESOURCE_DOES_NOT_EXIST",
    );
    mlflow_error(
        &s.post(
            &l.url("api/2.0/mlflow/runs/log-batch"),
            &bob(),
            json!({"run_id": run_id, "metrics": []}),
        )
        .await,
        404,
        "RESOURCE_DOES_NOT_EXIST",
    );
    mlflow_error(
        &s.post(
            &l.url("api/2.0/mlflow/runs/search"),
            &bob(),
            json!({"experiment_ids": [exp]}),
        )
        .await,
        404,
        "RESOURCE_DOES_NOT_EXIST",
    );
    let bobs = s
        .post(&create, &bob(), json!({"name": "ai.main.bobs"}))
        .await;
    assert!([403, 404].contains(&bobs.status), "{}", bobs.text());
    assert!(calls(&fake, "runs/search").is_empty() && calls(&fake, "runs/log-batch").is_empty());

    // A reader sees it and its runs, may not write; the name is the one a person gave.
    s.grant(&l.ws, &ana(), &l.schema, "user:bob", "reader")
        .await;
    let got = s.get(&by_id, &bob()).await;
    assert_eq!(got.status, 200, "{}", got.text());
    assert_eq!(got.json()["experiment"]["name"], "ai.main.churn");
    assert_eq!(
        s.get(&by_name, &bob()).await.json()["experiment"]["experiment_id"],
        exp
    );
    assert_eq!(s.get(&run_get, &bob()).await.status, 200);
    let found = s
        .post(
            &l.url("api/2.0/mlflow/experiments/search"),
            &bob(),
            json!({"max_results": 10}),
        )
        .await;
    assert_eq!(found.json()["experiments"][0]["name"], "ai.main.churn");
    assert!(found.json().get("next_page_token").is_none() && found.json().get("total").is_none());
    assert_eq!(
        s.post(
            &l.url("api/2.0/mlflow/runs/search"),
            &bob(),
            json!({"experiment_ids": [exp]})
        )
        .await
        .status,
        200
    );
    for (path, body) in [
        ("api/2.0/mlflow/runs/create", json!({"experiment_id": exp})),
        (
            "api/2.0/mlflow/runs/log-batch",
            json!({"run_id": run_id, "metrics": []}),
        ),
        (
            "api/2.0/mlflow/experiments/set-experiment-tag",
            json!({"experiment_id": exp, "key": "a", "value": "b"}),
        ),
    ] {
        let r = s.post(&l.url(path), &bob(), body).await;
        mlflow_error(&r, 403, "PERMISSION_DENIED");
    }

    // A contributor may write, and still not delete.
    s.grant(&l.ws, &ana(), &l.schema, "user:bob", "contributor")
        .await;
    assert_eq!(
        s.post(
            &l.url("api/2.0/mlflow/runs/log-batch"),
            &bob(),
            json!({"run_id": run_id, "metrics": []})
        )
        .await
        .status,
        200
    );
    let theirs = s
        .post(
            &l.url("api/2.0/mlflow/runs/create"),
            &bob(),
            json!({"experiment_id": exp}),
        )
        .await;
    assert_eq!(theirs.status, 200, "{}", theirs.text());
    mlflow_error(
        &s.post(
            &l.url("api/2.0/mlflow/experiments/delete"),
            &bob(),
            json!({"experiment_id": exp}),
        )
        .await,
        403,
        "PERMISSION_DENIED",
    );
    assert_eq!(
        s.post(
            &l.url("api/2.0/mlflow/experiments/delete"),
            &ana(),
            json!({"experiment_id": exp})
        )
        .await
        .status,
        200
    );
    assert_eq!(calls(&fake, "experiments/delete").len(), 1);

    // A run id is its own experiment's: a body that names another run is not smuggled through.
    mlflow_error(
        &s.post(
            &l.url("api/2.0/mlflow/runs/log-batch"),
            &bob(),
            json!({"run_id": run_id, "run_uuid": "another"}),
        )
        .await,
        400,
        "INVALID_PARAMETER_VALUE",
    );

    // Anything not on the list is not there: other MLflow areas, other methods, tricks.
    for (method, path) in [
        ("POST", "api/2.0/mlflow/registered-models/rename"),
        ("GET", "api/2.0/mlflow-artifacts/artifacts"),
        ("POST", "ajax-api/2.0/mlflow/experiments/create"),
        ("GET", "api/2.0/mlflow/experiments/create"),
        ("POST", "api/2.0/mlflow/experiments/../experiments/create"),
    ] {
        let r = if method == "GET" {
            s.get(&l.url(path), &ana()).await
        } else {
            s.post(&l.url(path), &ana(), json!({})).await
        };
        assert_eq!(r.status, 404, "{method} {path}: {}", r.text());
    }
    // Without a token it is not served at all, and /version is answered.
    assert_eq!(
        s.send("GET", &l.url("version"), None, axum::body::Body::empty())
            .await
            .status,
        401
    );
    assert_eq!(s.get(&l.url("version"), &bob()).await.text(), "3.18.0");
}

async fn experiments_are_not_shared_between_workspaces_or_found_by_a_guessed_id(
    s: Server,
    fake: Shared,
) {
    let l = lab(&s).await;
    let made = s
        .post(
            &l.url("api/2.0/mlflow/experiments/create"),
            &ana(),
            json!({"name": "ai.main.churn"}),
        )
        .await;
    let exp = made.json()["experiment_id"].as_str().unwrap().to_owned();
    // Something MLflow holds that this workspace never made, and another workspace's experiment with the same name.
    fake.lock()
        .unwrap()
        .experiments
        .push(("900".into(), format!("{}.ai.main.hidden", l.ws), true));
    fake.lock()
        .unwrap()
        .experiments
        .push(("901".into(), "other-ws.ai.main.churn".into(), true));
    let search = s
        .post(
            &l.url("api/2.0/mlflow/experiments/search"),
            &ana(),
            json!({"max_results": 100}),
        )
        .await;
    let names: Vec<&str> = search.json()["experiments"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["name"].as_str().unwrap())
        .collect::<Vec<_>>()
        .into_iter()
        .map(|n| Box::leak(n.to_owned().into_boxed_str()) as &str)
        .collect();
    assert_eq!(
        names,
        ["ai.main.churn"],
        "only what the catalog knows, in this workspace"
    );
    // A guessed id that MLflow has but the id map does not is not found, for the owner too.
    mlflow_error(
        &s.get(
            &format!(
                "{}?experiment_id=900",
                l.url("api/2.0/mlflow/experiments/get")
            ),
            &ana(),
        )
        .await,
        404,
        "RESOURCE_DOES_NOT_EXIST",
    );

    // Another organization's person, in their own workspace, using this experiment's id.
    let rita = Who {
        orgs: vec![(RIVAL.into(), "rival".into())],
        ..person("rita")
    }
    .with_role("account-admin");
    assert_eq!(
        s.post(&format!("/api/v1/orgs/{RIVAL}/account"), &rita, json!({}))
            .await
            .status,
        201
    );
    let theirs = s.workspace(&rita, RIVAL, "Theirs").await;
    let there = format!("/api/v1/workspaces/{theirs}/mlflow");
    mlflow_error(
        &s.get(
            &format!("{there}/api/2.0/mlflow/experiments/get?experiment_id={exp}"),
            &rita,
        )
        .await,
        404,
        "RESOURCE_DOES_NOT_EXIST",
    );
    mlflow_error(
        &s.post(
            &format!("{there}/api/2.0/mlflow/runs/create"),
            &rita,
            json!({"experiment_id": exp}),
        )
        .await,
        404,
        "RESOURCE_DOES_NOT_EXIST",
    );
    // And her own workspace's gateway lists nothing of ours; ours does not accept her token.
    let none = s
        .post(
            &format!("{there}/api/2.0/mlflow/experiments/search"),
            &rita,
            json!({"max_results": 10}),
        )
        .await;
    assert_eq!(none.json(), json!({"experiments": []}));
    assert!(
        [403, 404].contains(
            &s.get(&l.url("api/2.0/mlflow/experiments/search"), &rita)
                .await
                .status
        )
    );
}

async fn put_file(
    s: &Server,
    l: &Lab,
    who: &Who,
    path: &str,
    body: &[u8],
    declared: Option<usize>,
) -> common::Reply {
    let url = l.url(&format!("api/2.0/mlflow-artifacts/artifacts/{path}"));
    let length = declared.unwrap_or(body.len()).to_string();
    let extra = declared.is_some() || !body.is_empty();
    s.send_with_header(
        "PUT",
        &format!(
            "/api/v1/workspaces/{}/mlflow/{}",
            l.ws,
            url.rsplit_once("/mlflow/").unwrap().1
        ),
        Some(&common::token(who)),
        axum::body::Body::from(body.to_vec()),
        extra.then_some(("content-length", length.as_str())),
    )
    .await
}

async fn create_run(s: &Server, l: &Lab, name: &str) -> (String, String) {
    let experiment = s
        .post(
            &l.url("api/2.0/mlflow/experiments/create"),
            &ana(),
            json!({"name": name}),
        )
        .await;
    assert_eq!(experiment.status, 200, "{}", experiment.text());
    let experiment_id = experiment.json()["experiment_id"]
        .as_str()
        .unwrap()
        .to_owned();
    let run = s
        .post(
            &l.url("api/2.0/mlflow/runs/create"),
            &ana(),
            json!({"experiment_id": experiment_id}),
        )
        .await;
    assert_eq!(run.status, 200, "{}", run.text());
    let run_id = run.json()["run"]["info"]["run_id"]
        .as_str()
        .unwrap()
        .to_owned();
    (experiment_id, run_id)
}

fn paused_body(
    bytes: &'static [u8],
) -> (
    axum::body::Body,
    tokio::sync::oneshot::Sender<()>,
    tokio::sync::oneshot::Receiver<()>,
) {
    let (release, wait) = tokio::sync::oneshot::channel();
    let (started, reading) = tokio::sync::oneshot::channel();
    let body = axum::body::Body::from_stream(futures_util::stream::once(async move {
        let _ = started.send(());
        let _ = wait.await;
        Ok::<_, std::io::Error>(axum::body::Bytes::from_static(bytes))
    }));
    (body, release, reading)
}

async fn wait_for_upload(
    s: &Server,
    reading: tokio::sync::oneshot::Receiver<()>,
    run: &str,
    path: &str,
) {
    tokio::time::timeout(std::time::Duration::from_secs(5), reading)
        .await
        .expect("the handler did not read the upload")
        .expect("the handler dropped the body before reading it");
    let held: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM mlflow_uploads WHERE run_id = $1 AND path = $2")
            .bind(run)
            .bind(path)
            .fetch_one(s.app.db.pool())
            .await
            .unwrap();
    assert_eq!(
        held, 1,
        "the upload must be reserved before reading the body"
    );
}

async fn run_files_are_authorized_counted_and_kept_in_the_catalog(s: Server, fake: Shared) {
    let _ = fake;
    let l = lab(&s).await;
    let exp = s
        .post(
            &l.url("api/2.0/mlflow/experiments/create"),
            &ana(),
            json!({"name": "ai.main.files"}),
        )
        .await
        .json()["experiment_id"]
        .as_str()
        .unwrap()
        .to_owned();
    let run = s
        .post(
            &l.url("api/2.0/mlflow/runs/create"),
            &ana(),
            json!({"experiment_id": exp}),
        )
        .await
        .json()["run"]["info"]["run_id"]
        .as_str()
        .unwrap()
        .to_owned();
    let root = format!("{exp}/{run}/artifacts");
    let listing = |path: String| {
        let url = l.url(&format!("api/2.0/mlflow-artifacts/artifacts?path={path}"));
        let s = &s;
        async move { s.get(&url, &ana()).await }
    };

    // A file goes in, and is listed and read back as it was sent.
    assert_eq!(
        put_file(&s, &l, &ana(), &format!("{root}/a.txt"), b"hello", None)
            .await
            .status,
        200
    );
    assert_eq!(
        put_file(
            &s,
            &l,
            &ana(),
            &format!("{root}/dir/b.bin"),
            b"12345678",
            None
        )
        .await
        .status,
        200
    );
    let top = listing(root.clone()).await;
    assert_eq!(top.status, 200, "{}", top.text());
    let files = top.json()["files"].as_array().unwrap().clone();
    assert!(
        files.contains(&json!({"path": "a.txt", "is_dir": false, "file_size": 5})),
        "{files:?}"
    );
    assert!(
        files.contains(&json!({"path": "dir", "is_dir": true})),
        "{files:?}"
    );
    let inner = listing(format!("{root}/dir")).await.json();
    assert_eq!(
        inner["files"],
        json!([{"path": "b.bin", "is_dir": false, "file_size": 8}])
    );
    let got = s
        .get(
            &l.url(&format!("api/2.0/mlflow-artifacts/artifacts/{root}/a.txt")),
            &ana(),
        )
        .await;
    assert_eq!((got.status, got.bytes.as_slice()), (200, &b"hello"[..]));
    assert_eq!(got.content_type, "application/octet-stream");
    // It is in the catalog's own folder, and nowhere an upload left a temporary file.
    let folder = sqlx::query(
        "SELECT folder, key FROM mlflow_artifacts WHERE run_id = $1 AND path = 'a.txt'",
    )
    .bind(&run)
    .fetch_one(s.app.db.pool())
    .await
    .unwrap();

    assert_eq!(
        folder.get::<String, _>("key"),
        format!("mlflow/{exp}/{run}/a.txt")
    );
    assert!(
        s.app
            .places
            .open(
                &folder.get::<String, _>("folder"),
                &format!("mlflow/{exp}/{run}/a.txt")
            )
            .await
            .is_ok()
    );
    let held: i64 = sqlx::query("SELECT COUNT(*) AS n FROM mlflow_uploads")
        .fetch_one(s.app.db.pool())
        .await
        .unwrap()
        .get("n");
    assert_eq!(held, 0, "no upload is left holding quota");

    // A second upload replaces the first, and the size is the new one.
    assert_eq!(
        put_file(&s, &l, &ana(), &format!("{root}/a.txt"), b"hi", None)
            .await
            .status,
        200
    );
    let files = listing(root.clone()).await.json()["files"].clone();
    assert!(
        files
            .as_array()
            .unwrap()
            .contains(&json!({"path": "a.txt", "is_dir": false, "file_size": 2}))
    );

    // Someone with no grant on the experiment finds nothing: no list, no read, no write, no delete.
    for r in [
        s.get(
            &l.url(&format!("api/2.0/mlflow-artifacts/artifacts?path={root}")),
            &bob(),
        )
        .await,
        s.get(
            &l.url(&format!("api/2.0/mlflow-artifacts/artifacts/{root}/a.txt")),
            &bob(),
        )
        .await,
        put_file(&s, &l, &bob(), &format!("{root}/c.txt"), b"x", None).await,
        s.delete(
            &l.url(&format!("api/2.0/mlflow-artifacts/artifacts/{root}/a.txt")),
            &bob(),
        )
        .await,
    ] {
        mlflow_error(&r, 404, "RESOURCE_DOES_NOT_EXIST");
    }

    // A path that is not plain, an experiment and run that do not go together, and ids nobody made.
    for bad in [
        format!("{root}/../x"),
        format!("{root}/%2e%2e/x"),
        format!("{root}//x"),
        format!("{exp}/{run}/elsewhere/x"),
        format!("999/{run}/artifacts/x"),
        format!("{exp}/nosuchrun/artifacts/x"),
    ] {
        let r = put_file(&s, &l, &ana(), &bad, b"x", None).await;
        assert!(r.status == 404, "{bad}: {} {}", r.status, r.text());
    }
    // Multipart and any other artifact address do not exist.
    let r = s
        .post(
            &l.url("api/2.0/mlflow-artifacts/mpu/create/1/2/artifacts/x"),
            &ana(),
            json!({}),
        )
        .await;
    assert_eq!(r.status, 404);

    // The size must be said, may not be over the limit, and must be what arrives. A refused upload leaves nothing and holds nothing.
    let r = put_file(&s, &l, &ana(), &format!("{root}/nolen.txt"), b"", None).await;
    mlflow_error(&r, 400, "INVALID_PARAMETER_VALUE");
    let r = put_file(
        &s,
        &l,
        &ana(),
        &format!("{root}/big.bin"),
        b"x",
        Some(300 * 1024 * 1024),
    )
    .await;
    assert_eq!(r.status, 413, "{}", r.text());
    let r = put_file(
        &s,
        &l,
        &ana(),
        &format!("{root}/short.bin"),
        b"123",
        Some(10),
    )
    .await;
    assert_eq!(r.status, 400, "{}", r.text());
    let r = put_file(
        &s,
        &l,
        &ana(),
        &format!("{root}/long.bin"),
        b"123456",
        Some(3),
    )
    .await;
    assert_eq!(r.status, 400, "{}", r.text());
    let names: Vec<String> = listing(root.clone()).await.json()["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["path"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(names.len(), 2, "only a.txt and dir: {names:?}");
    let held: i64 = sqlx::query("SELECT COUNT(*) AS n FROM mlflow_uploads")
        .fetch_one(s.app.db.pool())
        .await
        .unwrap()
        .get("n");
    assert_eq!(held, 0, "refused uploads released their quota");

    // A crash: a reservation that was never finished is cleaned up by the sweep, and one that was published is finished.
    let stale = |id: &str, state: &str, path: &str, temp: &str| {
        let (id, state, path, temp) = (
            id.to_owned(),
            state.to_owned(),
            path.to_owned(),
            temp.to_owned(),
        );
        let (run, ws, folder) = (run.clone(), l.ws.clone(), folder.get::<String, _>("folder"));
        let pool = s.app.db.pool().clone();
        async move {
            sqlx::query("INSERT INTO mlflow_uploads (id, org_id, workspace_id, run_id, path, folder, temp, bytes, state, by_whom, created_ms, expires_ms) VALUES ($1, 'acme', $2, $3, $4, $5, $6, 3, $7, 'ana', 0, 1)")
                .bind(id).bind(ws).bind(run).bind(path).bind(folder).bind(temp).bind(state)
                .execute(&pool).await.unwrap();
        }
    };
    let folder_of = folder.get::<String, _>("folder");
    let mut up = s
        .app
        .places
        .begin_put(&folder_of, &format!("mlflow/_uploads/u1/{exp}"), 3)
        .await
        .unwrap();
    up.write(b"abc").await.unwrap();
    up.commit().await.unwrap();
    stale(
        "u1",
        "publishing",
        "crash.txt",
        &format!("mlflow/_uploads/u1/{exp}"),
    )
    .await;
    stale(
        "u2",
        "reserved",
        "never.txt",
        &format!("mlflow/_uploads/u2/{exp}"),
    )
    .await;
    assert_eq!(
        loamz_data_server::ai::mlflow::artifacts::sweep(&s.app)
            .await
            .unwrap(),
        2
    );
    let after = listing(root.clone()).await.json()["files"].clone();
    let after = after.as_array().unwrap();
    assert!(
        after.contains(&json!({"path": "crash.txt", "is_dir": false, "file_size": 3})),
        "{after:?}"
    );
    assert!(!after.iter().any(|f| f["path"] == "never.txt"));
    let got = s
        .get(
            &l.url(&format!(
                "api/2.0/mlflow-artifacts/artifacts/{root}/crash.txt"
            )),
            &ana(),
        )
        .await;
    assert_eq!(got.bytes, b"abc");
    assert!(
        s.app
            .places
            .open(&folder_of, &format!("mlflow/_uploads/u1/{exp}"))
            .await
            .is_err(),
        "the temporary key is gone"
    );

    // Delete: one file, then a folder; the experiment's drop takes the rest.
    let gone = s
        .delete(
            &l.url(&format!("api/2.0/mlflow-artifacts/artifacts/{root}/a.txt")),
            &ana(),
        )
        .await;
    assert_eq!(gone.status, 200, "{}", gone.text());
    assert_eq!(
        s.get(
            &l.url(&format!("api/2.0/mlflow-artifacts/artifacts/{root}/a.txt")),
            &ana()
        )
        .await
        .status,
        404
    );
    assert_eq!(
        s.delete(
            &l.url(&format!("api/2.0/mlflow-artifacts/artifacts/{root}/dir")),
            &ana()
        )
        .await
        .status,
        200
    );
    assert!(
        s.app
            .places
            .open(&folder_of, &format!("mlflow/{exp}/{run}/dir/b.bin"))
            .await
            .is_err()
    );
    assert_eq!(
        s.delete(
            &l.url(&format!("api/2.0/mlflow-artifacts/artifacts/{root}/dir")),
            &ana()
        )
        .await
        .status,
        404
    );
}

async fn two_uploads_of_the_same_name_do_not_overlap(s: Server, _fake: Shared) {
    let l = lab(&s).await;
    let (experiment, run) = create_run(&s, &l, "ai.main.concurrent").await;
    let path = format!("{experiment}/{run}/artifacts/same.txt");
    let (body, release, reading) = paused_body(b"first");
    let first_server = s.clone();
    let first_path = l.url(&format!("api/2.0/mlflow-artifacts/artifacts/{path}"));
    let first_token = common::token(&ana());
    let first = tokio::spawn(async move {
        first_server
            .send_with_header(
                "PUT",
                &first_path,
                Some(&first_token),
                body,
                Some(("content-length", "5")),
            )
            .await
    });
    wait_for_upload(&s, reading, &run, "same.txt").await;

    let second = put_file(&s, &l, &ana(), &path, b"second", None).await;
    mlflow_error(&second, 400, "RESOURCE_ALREADY_EXISTS");
    release.send(()).unwrap();
    let first = first.await.unwrap();
    assert_eq!(first.status, 200, "{}", first.text());
}

async fn upload_quotas_hold_at_their_exact_edges(s: Server, _fake: Shared) {
    let l = lab(&s).await;
    let folder: String = sqlx::query_scalar("SELECT folder FROM securables WHERE id = $1")
        .bind(&l.schema)
        .fetch_one(s.app.db.pool())
        .await
        .unwrap();

    let (experiment, run) = create_run(&s, &l, "ai.main.file_quota").await;
    sqlx::query(
        "WITH RECURSIVE files(i) AS (
            SELECT CAST(0 AS BIGINT)
            UNION ALL SELECT i + 1 FROM files WHERE i + 1 < $5
         )
         INSERT INTO mlflow_artifacts (workspace_id, run_id, path, folder, key, bytes, updated_ms)
         SELECT $1, $2, 'seed-' || CAST(i AS TEXT) || '.txt', $3, $4 || CAST(i AS TEXT) || '.txt', 0, 0
         FROM files",
    )
    .bind(&l.ws)
    .bind(&run)
    .bind(&folder)
    .bind(format!("mlflow/{experiment}/{run}/seed-"))
    .bind(loamz_data_server::ai::mlflow::artifacts::MAX_RUN_FILES - 1)
    .execute(s.app.db.pool())
    .await
    .unwrap();
    let root = format!("{experiment}/{run}/artifacts");
    assert_eq!(
        put_file(&s, &l, &ana(), &format!("{root}/last.txt"), b"x", None)
            .await
            .status,
        200
    );
    assert_eq!(
        put_file(&s, &l, &ana(), &format!("{root}/overflow.txt"), b"x", None)
            .await
            .status,
        413
    );

    let (experiment, run) = create_run(&s, &l, "ai.main.byte_quota").await;
    sqlx::query(
        "INSERT INTO mlflow_artifacts (workspace_id, run_id, path, folder, key, bytes, updated_ms) VALUES ($1, $2, 'seed.bin', $3, 'seed', $4, 0)",
    )
    .bind(&l.ws)
    .bind(&run)
    .bind(&folder)
    .bind(loamz_data_server::ai::mlflow::artifacts::MAX_RUN_BYTES - 1)
    .execute(s.app.db.pool())
    .await
    .unwrap();
    let root = format!("{experiment}/{run}/artifacts");
    assert_eq!(
        put_file(&s, &l, &ana(), &format!("{root}/last.bin"), b"x", None)
            .await
            .status,
        200
    );
    assert_eq!(
        put_file(&s, &l, &ana(), &format!("{root}/overflow.bin"), b"x", None)
            .await
            .status,
        413
    );

    let (experiment, run) = create_run(&s, &l, "ai.main.concurrent_quota").await;
    let now = loamz_data_server::kernel::now_ms();
    let mut tx = s.app.db.pool().begin().await.unwrap();
    for index in 0..loamz_data_server::ai::mlflow::artifacts::MAX_CONCURRENT - 1 {
        let id = format!("held-{index}");
        let path = format!("held-{index}.bin");
        sqlx::query(
            "INSERT INTO mlflow_uploads (id, org_id, workspace_id, run_id, path, folder, temp, bytes, state, by_whom, created_ms, expires_ms) VALUES ($1, 'acme', $2, $3, $4, $5, $6, 1, 'reserved', 'ana', $7, $8)",
        )
        .bind(id)
        .bind(&l.ws)
        .bind(&run)
        .bind(path.clone())
        .bind(&folder)
        .bind(format!("mlflow/_uploads/{path}/{experiment}"))
        .bind(now)
        .bind(now + 60_000)
        .execute(&mut *tx)
        .await
        .unwrap();
    }
    tx.commit().await.unwrap();
    let path = format!("{experiment}/{run}/artifacts/fourth.bin");
    let route = l.url(&format!("api/2.0/mlflow-artifacts/artifacts/{path}"));
    let token = common::token(&ana());
    let (body, release, reading) = paused_body(b"four");
    let first_server = s.clone();
    let fourth = tokio::spawn(async move {
        first_server
            .send_with_header(
                "PUT",
                &route,
                Some(&token),
                body,
                Some(("content-length", "4")),
            )
            .await
    });
    wait_for_upload(&s, reading, &run, "fourth.bin").await;
    let fifth = put_file(
        &s,
        &l,
        &ana(),
        &format!("{experiment}/{run}/artifacts/fifth.bin"),
        b"x",
        None,
    )
    .await;
    assert_eq!(fifth.status, 429, "{}", fifth.text());
    release.send(()).unwrap();
    assert_eq!(fourth.await.unwrap().status, 200);
}

async fn delete_during_upload_cannot_resurrect_a_file(s: Server, _fake: Shared) {
    let l = lab(&s).await;
    let (experiment, run) = create_run(&s, &l, "ai.main.delete_race").await;
    let path = format!("{experiment}/{run}/artifacts/race.txt");
    assert_eq!(
        put_file(&s, &l, &ana(), &path, b"old", None).await.status,
        200
    );

    let (body, release, reading) = paused_body(b"new");
    let upload_server = s.clone();
    let upload_path = l.url(&format!("api/2.0/mlflow-artifacts/artifacts/{path}"));
    let upload_token = common::token(&ana());
    let upload = tokio::spawn(async move {
        upload_server
            .send_with_header(
                "PUT",
                &upload_path,
                Some(&upload_token),
                body,
                Some(("content-length", "3")),
            )
            .await
    });
    wait_for_upload(&s, reading, &run, "race.txt").await;
    let deleted = s
        .delete(
            &l.url(&format!("api/2.0/mlflow-artifacts/artifacts/{path}")),
            &ana(),
        )
        .await;
    assert_eq!(deleted.status, 200, "{}", deleted.text());
    release.send(()).unwrap();
    assert_eq!(upload.await.unwrap().status, 200);
    let after = s
        .get(
            &l.url(&format!("api/2.0/mlflow-artifacts/artifacts/{path}")),
            &ana(),
        )
        .await;
    assert_eq!(
        after.status,
        404,
        "deleted artifact reappeared: {}",
        after.text()
    );
}

async fn artifact_routes_are_workspace_scoped_and_require_the_right_token(
    s: Server,
    _fake: Shared,
) {
    let l = lab(&s).await;
    let (experiment, run) = create_run(&s, &l, "ai.main.scope").await;
    let path = format!("{experiment}/{run}/artifacts/scoped.txt");
    assert_eq!(
        put_file(&s, &l, &ana(), &path, b"visible", None)
            .await
            .status,
        200
    );

    let unauthenticated = s
        .send(
            "GET",
            &l.url(&format!("api/2.0/mlflow-artifacts/artifacts/{path}")),
            None,
            axum::body::Body::empty(),
        )
        .await;
    assert_eq!(unauthenticated.status, 401, "{}", unauthenticated.text());

    s.grant(&l.ws, &ana(), &l.schema, "user:bob", "reader")
        .await;
    assert_eq!(
        s.get(
            &l.url(&format!("api/2.0/mlflow-artifacts/artifacts/{path}")),
            &bob(),
        )
        .await
        .status,
        200
    );
    for denied in [
        put_file(
            &s,
            &l,
            &bob(),
            &format!("{experiment}/{run}/artifacts/viewer.txt"),
            b"no",
            None,
        )
        .await,
        s.delete(
            &l.url(&format!("api/2.0/mlflow-artifacts/artifacts/{path}")),
            &bob(),
        )
        .await,
    ] {
        assert!(
            denied.status == 404
                || (denied.status == 403
                    && denied.content_type == "application/json"
                    && denied.json().get("error_code").is_some()),
            "viewer write was not denied with an MLflow error: {} {}",
            denied.status,
            denied.text()
        );
    }

    let other_ws = s.workspace(&ana(), common::ACME, "Other").await;
    let other = s
        .get(
            &format!(
                "/api/v1/workspaces/{other_ws}/mlflow/api/2.0/mlflow-artifacts/artifacts/{path}"
            ),
            &ana(),
        )
        .await;
    assert_eq!(
        other.status,
        404,
        "cross-workspace run path leaked: {}",
        other.text()
    );
}

fn span(trace: u8, name: &str, attrs: &[(&str, &str)]) -> Vec<u8> {
    use opentelemetry_proto::tonic::{
        collector::trace::v1::ExportTraceServiceRequest,
        common::v1::{AnyValue, KeyValue, any_value::Value},
        trace::v1::{ResourceSpans, ScopeSpans, Span},
    };
    use prost::Message;
    let attributes = attrs
        .iter()
        .map(|(k, v)| KeyValue {
            key: (*k).to_owned(),
            value: Some(AnyValue {
                value: Some(Value::StringValue((*v).to_owned())),
            }),
            ..Default::default()
        })
        .collect();
    ExportTraceServiceRequest {
        resource_spans: vec![ResourceSpans {
            scope_spans: vec![ScopeSpans {
                spans: vec![Span {
                    trace_id: vec![trace; 16],
                    span_id: vec![trace; 8],
                    name: name.to_owned(),
                    attributes,
                    ..Default::default()
                }],
                ..Default::default()
            }],
            ..Default::default()
        }],
    }
    .encode_to_vec()
}

async fn send_spans(
    s: &Server,
    l: &Lab,
    who: &Who,
    experiment: Option<&str>,
    kind: &str,
    body: Vec<u8>,
) -> common::Reply {
    let mut headers = vec![("content-type", kind)];
    if let Some(e) = experiment {
        headers.push(("x-mlflow-experiment-id", e));
    }
    s.send_with_headers(
        "POST",
        &format!("/api/v1/workspaces/{}/mlflow/v1/traces", l.ws),
        Some(&common::token(who)),
        axum::body::Body::from(body),
        &headers,
    )
    .await
}

async fn spans_sent_by_opentelemetry_get_the_same_rules_as_logged_traces(s: Server, fake: Shared) {
    use opentelemetry_proto::tonic::collector::trace::v1::ExportTraceServiceRequest;
    use prost::Message;
    let l = lab(&s).await;
    s.assign(&l.ws, &[&cy()]).await;
    s.grant(&l.ws, &ana(), &l.schema, "user:bob", "contributor")
        .await;
    s.grant(&l.ws, &ana(), &l.schema, "user:cy", "reader").await;
    let exp = s
        .post(
            &l.url("api/2.0/mlflow/experiments/create"),
            &ana(),
            json!({"name": "ai.main.otel"}),
        )
        .await
        .json()["experiment_id"]
        .as_str()
        .unwrap()
        .to_owned();
    let proto = "application/x-protobuf";
    let kept = |n: usize| fake.lock().unwrap().spans.len() == n;
    let good = span(
        1,
        "answer",
        &[
            ("mlflow.spanInputs", "my private question"),
            ("model", "m1"),
        ],
    );

    // Bob may write there: the spans arrive, with what they saw replaced by a note.
    let ok = send_spans(&s, &l, &bob(), Some(&exp), proto, good.clone()).await;
    assert_eq!(ok.status, 200, "{}", ok.text());
    assert_eq!(ok.content_type, proto);
    assert!(kept(1));
    let (sent_to, bytes) = fake.lock().unwrap().spans[0].clone();
    assert_eq!(sent_to, exp);
    let seen = ExportTraceServiceRequest::decode(&bytes[..]).unwrap();
    let text = format!("{seen:?}");
    assert!(!text.contains("private"), "content must not pass: {text}");
    assert!(
        text.contains("content not kept") && text.contains("m1"),
        "{text}"
    );

    // More spans for the same trace from the same person are fine; another person's are not, and neither does a reader write.
    assert_eq!(
        send_spans(&s, &l, &bob(), Some(&exp), proto, good.clone())
            .await
            .status,
        200
    );
    mlflow_error(
        &send_spans(&s, &l, &ana(), Some(&exp), proto, good.clone()).await,
        404,
        "RESOURCE_DOES_NOT_EXIST",
    );
    mlflow_error(
        &send_spans(&s, &l, &cy(), Some(&exp), proto, span(2, "x", &[])).await,
        403,
        "PERMISSION_DENIED",
    );
    assert!(kept(2));

    // The standard client sends a trace's spans over OTLP and then its record: the same person's record is accepted (it is theirs
    // already), and anyone else naming that id is told it is not there, before MLflow hears anything.
    let record = |id: &str| {
        json!({"trace": {"trace_info": {
            "trace_id": id,
            "trace_location": {"type": "MLFLOW_EXPERIMENT", "mlflow_experiment": {"experiment_id": exp}},
            "tags": {"note": "evaluation row"}
        }}})
    };
    let owned = format!("tr-{}", "01".repeat(16));
    let create = l.url("api/3.0/mlflow/traces");
    mlflow_error(
        &s.post(&create, &ana(), record(&owned)).await,
        404,
        "RESOURCE_DOES_NOT_EXIST",
    );
    assert!(calls(&fake, "traces/create").is_empty());
    let mine = s.post(&create, &bob(), record(&owned)).await;
    assert_eq!(mine.status, 200, "{}", mine.text());
    assert_eq!(calls(&fake, "traces/create").len(), 1);
    // Twice is the same answer (a client that retries), and a name that is not a trace id is refused.
    assert_eq!(s.post(&create, &bob(), record(&owned)).await.status, 200);
    mlflow_error(
        &s.post(&create, &bob(), record("not-a-trace")).await,
        404,
        "RESOURCE_DOES_NOT_EXIST",
    );
    // The scores a program attaches afterwards (evaluation) are the trace's owner's to write; others do not even see the trace, and a
    // credential in a score refuses it whole.
    let score = l.url(&format!("api/3.0/mlflow/traces/{owned}/assessments"));
    let assessment = |note: &str| json!({"assessment": {"assessment_name": "exact", "feedback": {"value": true}, "rationale": note}});
    let judged = s.post(&score, &bob(), assessment("same words")).await;
    assert_eq!(judged.status, 200, "{}", judged.text());
    assert_eq!(calls(&fake, "traces/assessment").len(), 1);
    mlflow_error(
        &s.post(&score, &cy(), assessment("x")).await,
        404,
        "RESOURCE_DOES_NOT_EXIST",
    );
    mlflow_error(
        &s.post(
            &score,
            &bob(),
            assessment("Authorization: Bearer abcdefghijklmnopqrstuvwxyz"),
        )
        .await,
        400,
        "INVALID_PARAMETER_VALUE",
    );
    assert_eq!(calls(&fake, "traces/assessment").len(), 1);

    // A credential anywhere refuses everything in the request; the upstream hears nothing.
    let leaky = span(
        3,
        "call",
        &[("note", "Authorization: Bearer abcdefghijklmnopqrstuvwxyz")],
    );
    mlflow_error(
        &send_spans(&s, &l, &bob(), Some(&exp), proto, leaky).await,
        400,
        "INVALID_PARAMETER_VALUE",
    );
    let keyed = span(4, "call", &[("password", "hunter2")]);
    mlflow_error(
        &send_spans(&s, &l, &bob(), Some(&exp), proto, keyed).await,
        400,
        "INVALID_PARAMETER_VALUE",
    );
    // Not protobuf, no experiment, a stranger's experiment, garbage, compression: all refused.
    mlflow_error(
        &send_spans(
            &s,
            &l,
            &bob(),
            Some(&exp),
            "application/json",
            b"{}".to_vec(),
        )
        .await,
        400,
        "INVALID_PARAMETER_VALUE",
    );
    mlflow_error(
        &send_spans(&s, &l, &bob(), None, proto, good.clone()).await,
        400,
        "INVALID_PARAMETER_VALUE",
    );
    mlflow_error(
        &send_spans(&s, &l, &bob(), Some("999"), proto, good.clone()).await,
        404,
        "RESOURCE_DOES_NOT_EXIST",
    );
    mlflow_error(
        &send_spans(&s, &l, &bob(), Some(&exp), proto, vec![0xff, 0xff, 0xff]).await,
        400,
        "INVALID_PARAMETER_VALUE",
    );
    // An empty export is valid and says nothing.
    assert_eq!(
        send_spans(&s, &l, &bob(), Some(&exp), proto, Vec::new())
            .await
            .status,
        200
    );
    assert!(kept(2), "nothing refused may reach MLflow");

    // When the experiment keeps content, content passes.
    fake.lock().unwrap().keeps_content = true;
    let keep = span(6, "answer", &[("mlflow.spanInputs", "my private question")]);
    assert_eq!(
        send_spans(&s, &l, &bob(), Some(&exp), proto, keep)
            .await
            .status,
        200
    );
    let (_, bytes) = fake.lock().unwrap().spans[2].clone();
    assert!(
        format!(
            "{:?}",
            ExportTraceServiceRequest::decode(&bytes[..]).unwrap()
        )
        .contains("private")
    );
}

async fn traces_are_private_to_their_maker_cleaned_and_kept_in_the_catalog(
    s: Server,
    fake: Shared,
) {
    let l = lab(&s).await;
    s.assign(&l.ws, &[&cy()]).await;
    s.grant(&l.ws, &ana(), &l.schema, "user:bob", "contributor")
        .await;
    s.grant(&l.ws, &ana(), &l.schema, "user:cy", "reader").await;
    let exp = s
        .post(
            &l.url("api/2.0/mlflow/experiments/create"),
            &ana(),
            json!({"name": "ai.main.traced"}),
        )
        .await
        .json()["experiment_id"]
        .as_str()
        .unwrap()
        .to_owned();
    let trace_info = |id: &str, note: &str| {
        json!({"trace": {"trace_info": {
            "trace_id": id,
            "trace_location": {"type": "MLFLOW_EXPERIMENT", "mlflow_experiment": {"experiment_id": exp}},
            "request_preview": "my private question",
            "response_preview": "a private answer",
            "tags": {"note": note}
        }}})
    };
    let create = l.url("api/3.0/mlflow/traces");

    // Bob (who may write to the experiment) makes a trace. The upstream hears of it without what the spans saw.
    let made = s.post(&create, &bob(), trace_info("tr-aa11", "fine")).await;
    assert_eq!(made.status, 200, "{}", made.text());
    let sent = &calls(&fake, "traces/create")[0];
    assert!(
        !sent.to_string().contains("private"),
        "no content without the experiment's say-so: {sent}"
    );
    // A trace with a credential in it is refused whole, and MLflow never hears of it.
    let refused = s
        .post(
            &create,
            &bob(),
            trace_info(
                "tr-bad1",
                "Authorization: Bearer abcdefghijklmnopqrstuvwxyz",
            ),
        )
        .await;
    mlflow_error(&refused, 400, "INVALID_PARAMETER_VALUE");
    assert_eq!(calls(&fake, "traces/create").len(), 1);
    // Someone who may only read can see the experiment but not write to it.
    mlflow_error(
        &s.post(&create, &cy(), trace_info("tr-cc33", "x")).await,
        403,
        "PERMISSION_DENIED",
    );

    // Private: the maker and the experiment's owner read it; a reader of the experiment does not, and finds nothing by search.
    let one = l.url("api/3.0/mlflow/traces/get?trace_id=tr-aa11");
    assert_eq!(s.get(&one, &bob()).await.status, 200);
    assert_eq!(s.get(&one, &ana()).await.status, 200);
    mlflow_error(&s.get(&one, &cy()).await, 404, "RESOURCE_DOES_NOT_EXIST");
    let search = |who: Who| {
        let (s, l, exp) = (&s, &l, exp.clone());
        async move {
            s.post(
                &l.url("api/3.0/mlflow/traces/search"),
                &who,
                json!({"locations": [{"type": "MLFLOW_EXPERIMENT", "mlflow_experiment": {"experiment_id": exp}}], "max_results": 10}),
            )
            .await
        }
    };
    for (who, found) in [(bob(), 1), (ana(), 1), (cy(), 0)] {
        let r = search(who).await;
        assert_eq!(r.status, 200, "{}", r.text());
        assert_eq!(
            r.json()["traces"].as_array().unwrap().len(),
            found,
            "{}",
            r.text()
        );
        assert!(
            r.json().get("next_page_token").is_none(),
            "no token that could count what is hidden"
        );
    }

    // Its spans: cleaned on the way in, kept in the catalog's folder, read only by those who may see the trace.
    let file = format!("{exp}/traces/tr-aa11/artifacts/traces.json");
    let spans = json!({"spans": [{"name": "work", "attributes": {"mlflow.spanInputs": "{\"q\": \"private question\"}", "mlflow.spanType": "\"CHAIN\""}}]}).to_string();
    assert_eq!(
        put_file(&s, &l, &bob(), &file, spans.as_bytes(), None)
            .await
            .status,
        200
    );
    let got = s
        .get(
            &l.url(&format!("api/2.0/mlflow-artifacts/artifacts/{file}")),
            &bob(),
        )
        .await;
    assert_eq!(got.status, 200, "{}", got.text());
    assert!(
        got.text().contains("CHAIN")
            && got.text().contains("work")
            && !got.text().contains("private question"),
        "{}",
        got.text()
    );
    mlflow_error(
        &s.get(
            &l.url(&format!("api/2.0/mlflow-artifacts/artifacts/{file}")),
            &cy(),
        )
        .await,
        404,
        "RESOURCE_DOES_NOT_EXIST",
    );
    assert_eq!(
        put_file(
            &s,
            &l,
            &cy(),
            &format!("{exp}/traces/tr-aa11/artifacts/traces.json"),
            b"{}",
            None
        )
        .await
        .status,
        404
    );
    let leaky =
        json!({"spans": [{"name": "x", "attributes": {"url": "postgres://data:hunter2@db/data"}}]})
            .to_string();
    let r = put_file(&s, &l, &bob(), &file, leaky.as_bytes(), None).await;
    mlflow_error(&r, 400, "INVALID_PARAMETER_VALUE");
    // Only the one file a trace has.
    assert_eq!(
        put_file(
            &s,
            &l,
            &bob(),
            &format!("{exp}/traces/tr-aa11/artifacts/other.bin"),
            b"{}",
            None
        )
        .await
        .status,
        404
    );

    // An owner can turn content on for the experiment; then previews and span content are kept.
    fake.lock().unwrap().keeps_content = true;
    assert_eq!(
        s.post(&create, &bob(), trace_info("tr-bb22", "fine"))
            .await
            .status,
        200
    );
    assert!(
        calls(&fake, "traces/create")[1]
            .to_string()
            .contains("my private question")
    );

    // Deleting names its traces; one the caller may not see is not there, and a delete of "everything older" is refused.
    let del = l.url("api/2.0/mlflow/traces/delete-traces");
    mlflow_error(
        &s.post(
            &del,
            &cy(),
            json!({"experiment_id": exp, "request_ids": ["tr-aa11"]}),
        )
        .await,
        403,
        "PERMISSION_DENIED",
    );
    mlflow_error(
        &s.post(
            &del,
            &bob(),
            json!({"experiment_id": exp, "max_timestamp_millis": 1}),
        )
        .await,
        400,
        "INVALID_PARAMETER_VALUE",
    );
    let gone = s
        .post(
            &del,
            &bob(),
            json!({"experiment_id": exp, "request_ids": ["tr-aa11"]}),
        )
        .await;
    assert_eq!(gone.status, 200, "{}", gone.text());
    mlflow_error(&s.get(&one, &bob()).await, 404, "RESOURCE_DOES_NOT_EXIST");
    let left: i64 =
        sqlx::query("SELECT COUNT(*) AS n FROM mlflow_artifacts WHERE run_id = 'tr-aa11'")
            .fetch_one(s.app.db.pool())
            .await
            .unwrap()
            .get("n");
    assert_eq!(left, 0, "its file went with it");
}

/// The cookie a session answer set.
fn ui_cookie(r: &common::Reply) -> String {
    r.header("set-cookie")
        .strip_prefix("loamz_ml=")
        .and_then(|rest| rest.split(';').next())
        .unwrap_or("")
        .to_owned()
}

/// What the console does to open `MLflow`'s screens: a one-time ticket from the person's own session, redeemed at `MLflow`'s own address.
/// Gives the redemption's answer (it sets the cookie).
pub async fn redeem_ticket(s: &Server, ws: &str, who: &Who) -> common::Reply {
    let made = s
        .post(
            &format!("/api/v1/workspaces/{ws}/mlflow-ui/session"),
            who,
            json!({}),
        )
        .await;
    assert_eq!(made.status, 200, "{}", made.text());
    let ticket = made.json()["ticket"].as_str().unwrap().to_owned();
    assert!(
        made.header("set-cookie").is_empty(),
        "no cookie on the console's own address"
    );
    s.send_with_headers(
        "GET",
        &format!("/mlflow-ui/exchange?ticket={ticket}"),
        None,
        axum::body::Body::empty(),
        &[("x-forwarded-host", format!("m-{ws}.data.test").as_str())],
    )
    .await
}

/// The cookie a person gets by opening `MLflow`'s screens.
pub async fn ui_cookie_for(s: &Server, ws: &str, who: &Who) -> String {
    ui_cookie(&redeem_ticket(s, ws, who).await)
}

async fn the_framed_page_answers_only_to_the_persons_cookie_on_their_site(
    s: Server,
    _fake: Shared,
) {
    let l = lab(&s).await;
    let session = format!("/api/v1/workspaces/{}/mlflow-ui/session", l.ws);
    let host = format!("m-{}.data.test", l.ws);
    let get = |path: &'static str, cookie: Option<String>, host: String| {
        let s = &s;
        async move {
            let mut headers = vec![("x-forwarded-host".to_owned(), host)];
            if let Some(c) = cookie {
                headers.push(("cookie".to_owned(), format!("a=b; loamz_ml={c}; c=d")));
            }
            let extra: Vec<(&str, &str)> = headers
                .iter()
                .map(|(k, v)| (k.as_str(), v.as_str()))
                .collect();
            s.send_with_headers("GET", path, None, axum::body::Body::empty(), &extra)
                .await
        }
    };

    // A person opens it with a ticket, used once at MLflow's own address: the cookie that comes back scripts cannot read, only for `/mlflow-ui/`.
    let opened = redeem_ticket(&s, &l.ws, &ana()).await;
    assert!(
        opened.status == 303 || opened.status == 302 || opened.status == 307,
        "{} {}",
        opened.status,
        opened.text()
    );
    let set = opened.header("set-cookie");
    for part in [
        "loamz_ml=",
        "HttpOnly",
        "Secure",
        "SameSite=Strict",
        "Path=/mlflow-ui/",
    ] {
        assert!(set.contains(part), "{part} missing from {set}");
    }
    let cookie = ui_cookie(&opened);
    assert!(cookie.len() > 30);
    let kept: i64 = sqlx::query("SELECT COUNT(*) AS n FROM mlflow_ui_sessions WHERE id_hash = $1")
        .bind(&cookie)
        .fetch_one(s.app.db.pool())
        .await
        .unwrap()
        .get("n");
    assert_eq!(kept, 0, "only the hash is kept");

    // The page: MLflow's own, with its sidebar, and not for anyone else's frame.
    let page = get("/mlflow-ui/", Some(cookie.clone()), host.clone()).await;
    assert_eq!(page.status, 200, "{}", page.text());
    assert!(
        page.text().contains("<title>MLflow</title>"),
        "MLflow's own page"
    );
    assert!(
        page.text()
            .contains("aside a[href*=\"#/gateway\"]{display:none!important}"),
        "links to what is not governed yet are hidden"
    );
    assert!(
        !page.text().contains("aside{display:none"),
        "its sidebar is not hidden"
    );
    assert!(
        page.header("content-security-policy")
            .contains(&format!("frame-ancestors w-{}.data.test", l.ws))
    );
    assert_eq!(page.header("cache-control"), "no-store");
    // A static file passes through; a path that climbs, and every other call, is 404 until it has its own check.
    let js = get(
        "/mlflow-ui/static-files/static/js/main.js",
        Some(cookie.clone()),
        host.clone(),
    )
    .await;
    assert_eq!(js.status, 200);
    assert_eq!(js.header("content-type"), "application/javascript");
    for path in [
        "/mlflow-ui/static-files/%2e%2e/version",
        "/mlflow-ui/ajax-api/2.0/mlflow/users/current",
        "/mlflow-ui/ajax-api/2.0/mlflow/nothing",
    ] {
        assert_eq!(
            get(path, Some(cookie.clone()), host.clone()).await.status,
            404,
            "{path}"
        );
    }

    // No cookie, a made-up one, or another workspace's site: nothing.
    assert_eq!(get("/mlflow-ui/", None, host.clone()).await.status, 401);
    assert_eq!(
        get("/mlflow-ui/", Some("ms_nope".into()), host.clone())
            .await
            .status,
        401
    );
    let elsewhere = format!("m-{}.data.test", "00000000-0000-0000-0000-000000000000");
    assert_eq!(
        get("/mlflow-ui/", Some(cookie.clone()), elsewhere)
            .await
            .status,
        404
    );
    assert_eq!(
        get(
            "/mlflow-ui/static-files/static/js/main.js",
            None,
            host.clone()
        )
        .await
        .status,
        401
    );

    // Someone outside the workspace cannot open one; a member can, and when they are unassigned theirs ends.
    assert_eq!(s.post(&session, &cy(), json!({})).await.status, 404);
    let bob_cookie = ui_cookie_for(&s, &l.ws, &bob()).await;
    assert_eq!(
        get("/mlflow-ui/", Some(bob_cookie.clone()), host.clone())
            .await
            .status,
        200
    );
    let gone = s
        .delete(
            &format!("/api/v1/workspaces/{}/members/user:bob", l.ws),
            &ana(),
        )
        .await;
    assert!(gone.status == 204 || gone.status == 200, "{}", gone.text());
    assert_eq!(
        get("/mlflow-ui/", Some(bob_cookie), host.clone())
            .await
            .status,
        401
    );

    // Ending a session ends it, and the audit log has both.
    assert_eq!(s.delete(&session, &ana()).await.status, 204);
    assert_eq!(get("/mlflow-ui/", Some(cookie), host).await.status, 401);
    let log: Vec<String> =
        sqlx::query_scalar("SELECT action FROM audit WHERE action LIKE 'workspace.mlflow-ui.%'")
            .fetch_all(s.app.db.pool())
            .await
            .unwrap();
    assert!(log.iter().any(|a| a == "workspace.mlflow-ui.open"));
}

/// What the framed screens may ask: reads, through the gateway's own checks; never a write; GraphQL only in the two known queries.
async fn the_framed_screens_get_reads_with_the_gateways_checks_and_nothing_more(
    s: Server,
    fake: Shared,
) {
    let l = lab(&s).await;
    let made = s
        .post(
            &l.url("api/2.0/mlflow/experiments/create"),
            &ana(),
            json!({"name": "ai.main.churn"}),
        )
        .await;
    let exp = made.json()["experiment_id"].as_str().unwrap().to_owned();
    let run = s
        .post(
            &l.url("api/2.0/mlflow/runs/create"),
            &ana(),
            json!({"experiment_id": exp, "user_id": "ana"}),
        )
        .await;
    let run_id = run.json()["run"]["info"]["run_id"]
        .as_str()
        .unwrap()
        .to_owned();
    fake.lock()
        .unwrap()
        .experiments
        .push(("900".into(), format!("{}.ai.main.hidden", l.ws), true));

    let host = format!("m-{}.data.test", l.ws);
    let ws_id = l.ws.clone();
    let cookie_of = |who: &Who| {
        let (s, ws_id) = (&s, ws_id.clone());
        let who = who.clone();
        async move { ui_cookie_for(s, &ws_id, &who).await }
    };
    let ana_cookie = cookie_of(&ana()).await;
    let bob_cookie = cookie_of(&bob()).await;
    let ui = |method: &'static str, path: String, cookie: String, body: Option<Value>| {
        let (s, host) = (&s, host.clone());
        async move {
            let cookie = format!("loamz_ml={cookie}");
            let mut extra = vec![
                ("x-forwarded-host", host.as_str()),
                ("cookie", cookie.as_str()),
            ];
            if body.is_some() {
                extra.push(("content-type", "application/json"));
            }
            let body = body.map_or_else(axum::body::Body::empty, |b| {
                axum::body::Body::from(b.to_string())
            });
            s.send_with_headers(method, &format!("/mlflow-ui/{path}"), None, body, &extra)
                .await
        }
    };

    // A read the gateway already knows: answered with the names people gave, for the person who may see it; Bob may not, so for him it is not there.
    let get = ui(
        "GET",
        format!("ajax-api/2.0/mlflow/experiments/get?experiment_id={exp}"),
        ana_cookie.clone(),
        None,
    )
    .await;
    assert_eq!(get.status, 200, "{}", get.text());
    assert_eq!(get.json()["experiment"]["name"], "ai.main.churn");
    assert_eq!(
        ui(
            "GET",
            format!("ajax-api/2.0/mlflow/experiments/get?experiment_id={exp}"),
            bob_cookie.clone(),
            None
        )
        .await
        .status,
        404
    );
    // The list the page asks for with a `GET` is the gateway's search: only what the catalog knows, here.
    let list = ui(
        "GET",
        "ajax-api/2.0/mlflow/experiments/search?max_results=25&order_by=name+ASC".into(),
        ana_cookie.clone(),
        None,
    )
    .await;
    assert_eq!(list.status, 200, "{}", list.text());
    let names: Vec<String> = list.json()["experiments"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["name"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(names, ["ai.main.churn"]);

    // Features we do not govern yet answer with nothing; calls the page makes that nobody needs are 404.
    let scorers = ui(
        "GET",
        "ajax-api/3.0/mlflow/scorers/list?experiment_id=1".into(),
        ana_cookie.clone(),
        None,
    )
    .await;
    assert_eq!(
        (
            scorers.status,
            scorers.json()["scorers"].as_array().map(Vec::len)
        ),
        (200, Some(0))
    );
    for path in [
        "ajax-api/2.0/mlflow/users/current",
        "ajax-api/3.0/mlflow/assistant/config",
        "ajax-api/2.0/mlflow/nothing",
        "api/2.0/mlflow/experiments/get?experiment_id=1",
    ] {
        assert_eq!(
            ui("GET", path.into(), ana_cookie.clone(), None)
                .await
                .status,
            404,
            "{path}"
        );
    }
    // The page's own switches: its AI Gateway is not governed here, so the answer says it is off.
    let info = ui(
        "GET",
        "ajax-api/3.0/mlflow/server-info".into(),
        ana_cookie.clone(),
        None,
    )
    .await;
    assert_eq!(info.status, 200, "{}", info.text());
    assert_eq!(info.json()["features_enabled"]["gateway"], false);
    // A model-versions search the gateway cannot answer (not by one model's name) is empty, not an error.
    let versions = ui(
        "GET",
        "ajax-api/2.0/mlflow/model-versions/search?filter=run_id%3D%27x%27".into(),
        ana_cookie.clone(),
        None,
    )
    .await;
    assert_eq!(
        (
            versions.status,
            versions.json()["model_versions"].as_array().map(Vec::len)
        ),
        (200, Some(0))
    );

    // The frame never writes: every write the gateway has is 404 here, and the experiment is still there.
    for (path, body) in [
        (
            "ajax-api/2.0/mlflow/experiments/delete",
            json!({"experiment_id": exp}),
        ),
        ("ajax-api/2.0/mlflow/runs/delete", json!({"run_id": run_id})),
        (
            "ajax-api/2.0/mlflow/runs/set-tag",
            json!({"run_id": run_id, "key": "a", "value": "b"}),
        ),
        (
            "ajax-api/2.0/mlflow/experiments/create",
            json!({"name": "ai.main.sneaky"}),
        ),
        (
            "ajax-api/2.0/mlflow/registered-models/create",
            json!({"name": "ai.main.m"}),
        ),
    ] {
        assert_eq!(
            ui("POST", path.into(), ana_cookie.clone(), Some(body))
                .await
                .status,
            404,
            "{path}"
        );
    }
    assert!(
        calls(&fake, "experiments/delete").is_empty() && calls(&fake, "runs/delete").is_empty()
    );
    assert_eq!(
        s.get(
            &l.url(&format!(
                "api/2.0/mlflow/experiments/get?experiment_id={exp}"
            )),
            &ana()
        )
        .await
        .status,
        200
    );

    // GraphQL: the two queries the pages send, word for word, for what the caller may see. Anything else is 404 before MLflow sees it.
    let experiment_query =
        include_str!("../../src/ai/mlflow/graphql/MlflowGetExperimentQuery.graphql");
    let run_query = include_str!("../../src/ai/mlflow/graphql/GetRun.graphql");
    let ask = |name: &'static str, query: String, variables: Value, cookie: String| {
        let body = json!({"operationName": name, "query": query, "variables": variables});
        ui("POST", "graphql".into(), cookie, Some(body))
    };
    let good = ask(
        "MlflowGetExperimentQuery",
        experiment_query.into(),
        json!({"input": {"experimentId": exp}}),
        ana_cookie.clone(),
    )
    .await;
    assert_eq!(good.status, 200, "{}", good.text());
    let shown = &good.json()["data"]["mlflowGetExperiment"]["experiment"];
    assert_eq!(shown["name"], "ai.main.churn", "no workspace prefix");
    assert_eq!(
        shown["artifactLocation"], "",
        "nothing of where MLflow keeps files"
    );
    let good = ask(
        "GetRun",
        run_query.into(),
        json!({"data": {"runId": run_id}}),
        ana_cookie.clone(),
    )
    .await;
    assert_eq!(good.status, 200, "{}", good.text());
    assert_eq!(calls(&fake, "graphql").len(), 2);
    // Reformatted, it is still the same query; a changed one, a wrong name, extra variables, an id that is not ours or not visible: 404, and nothing sent.
    let reformatted = experiment_query.replace("  ", " ").replace('\n', " ");
    assert_eq!(
        ask(
            "MlflowGetExperimentQuery",
            reformatted,
            json!({"input": {"experimentId": exp}}),
            ana_cookie.clone()
        )
        .await
        .status,
        200
    );
    let before = calls(&fake, "graphql").len();
    let widened = experiment_query.replace(
        "lifecycleStage",
        "lifecycleStage tags { key } storageSecret",
    );
    assert_eq!(
        ask(
            "MlflowGetExperimentQuery",
            widened,
            json!({"input": {"experimentId": exp}}),
            ana_cookie.clone()
        )
        .await
        .status,
        404
    );
    assert_eq!(
        ask(
            "GetRun",
            experiment_query.into(),
            json!({"data": {"runId": run_id}}),
            ana_cookie.clone()
        )
        .await
        .status,
        404,
        "a known name over another query"
    );
    assert_eq!(
        ask(
            "MlflowGetExperimentQuery",
            experiment_query.into(),
            json!({"input": {"experimentId": exp, "extra": 1}}),
            ana_cookie.clone()
        )
        .await
        .status,
        404
    );
    assert_eq!(
        ask(
            "MlflowGetExperimentQuery",
            experiment_query.into(),
            json!({"input": {"experimentId": "900"}}),
            ana_cookie.clone()
        )
        .await
        .status,
        404,
        "MLflow has it, this workspace never made it"
    );
    assert_eq!(
        ask(
            "MlflowGetExperimentQuery",
            experiment_query.into(),
            json!({"input": {"experimentId": exp}}),
            bob_cookie.clone()
        )
        .await
        .status,
        404
    );
    assert_eq!(
        ask(
            "GetRun",
            run_query.into(),
            json!({"data": {"runId": run_id}}),
            bob_cookie.clone()
        )
        .await
        .status,
        404
    );
    assert_eq!(
        ask(
            "Introspection",
            "{ __schema { types { name } } }".into(),
            json!({}),
            ana_cookie.clone()
        )
        .await
        .status,
        404
    );
    assert_eq!(
        calls(&fake, "graphql").len(),
        before,
        "none of those reached MLflow"
    );
    // Nothing without the cookie.
    let anon = s
        .send_with_headers(
            "POST",
            "/mlflow-ui/graphql",
            None,
            axum::body::Body::from("{}"),
            &[("x-forwarded-host", host.as_str())],
        )
        .await;
    assert_eq!(anon.status, 401);
}

async fn a_person_may_hold_a_few_sessions_and_signing_out_ends_them_all(s: Server, _fake: Shared) {
    let l = lab(&s).await;
    let session = format!("/api/v1/workspaces/{}/mlflow-ui/session", l.ws);
    let host = format!("m-{}.data.test", l.ws);
    let status = |cookie: String| {
        let (s, host) = (&s, host.clone());
        async move {
            let cookie = format!("loamz_ml={cookie}");
            s.send_with_headers(
                "GET",
                "/mlflow-ui/",
                None,
                axum::body::Body::empty(),
                &[
                    ("x-forwarded-host", host.as_str()),
                    ("cookie", cookie.as_str()),
                ],
            )
            .await
            .status
        }
    };
    // Another tab or device does not end the first one.
    let first = ui_cookie_for(&s, &l.ws, &ana()).await;
    let second = ui_cookie_for(&s, &l.ws, &ana()).await;
    assert_ne!(first, second);
    assert_eq!(status(first.clone()).await, 200);
    assert_eq!(status(second.clone()).await, 200);
    // The short token a framed tool queries with is not a session: opening more screens must not take it away.
    let identity =
        loamz_data_server::governance::context::identity_of(&s.app, &common::token(&ana()))
            .await
            .unwrap();
    let tool =
        loamz_data_server::governance::workspaces::ui_session::tool_token(&s.app, &identity, &l.ws)
            .await
            .unwrap();
    // Only the newest five are kept.
    let mut all = vec![first.clone(), second.clone()];
    for _ in 0..5 {
        all.push(ui_cookie_for(&s, &l.ws, &ana()).await);
    }
    assert_eq!(status(first).await, 401, "the oldest went");
    assert_eq!(status(second).await, 401);
    assert_eq!(status(all[6].clone()).await, 200);
    assert!(
        loamz_data_server::governance::workspaces::ui_session::authenticate_tool_token(
            &s.app, &tool
        )
        .await
        .is_ok(),
        "a tool token outlives other sessions being trimmed"
    );
    // Bob's are his own: signing out is for the person who signs out.
    s.assign(&l.ws, &[&bob()]).await;
    let bobs = ui_cookie_for(&s, &l.ws, &bob()).await;
    assert_eq!(s.delete(&session, &ana()).await.status, 204);
    for cookie in &all[2..] {
        assert_eq!(
            status(cookie.clone()).await,
            401,
            "signing out ended every one of Ana's"
        );
    }
    assert_eq!(status(bobs).await, 200);
}

/// Dropping an experiment takes everything it holds in `MLflow` with it: its runs, and its name is freed for another.
async fn dropping_an_experiment_removes_its_runs_upstream_and_frees_its_name(
    s: Server,
    fake: Shared,
) {
    let l = lab(&s).await;
    let (experiment, run) = create_run(&s, &l, "ai.main.doomed").await;
    let securable: String = sqlx::query_scalar(
        "SELECT securable_id FROM mlflow_objects WHERE workspace_id = $1 AND kind = 'experiment' AND upstream_id = $2",
    )
    .bind(&l.ws)
    .bind(&experiment)
    .fetch_one(s.app.db.pool())
    .await
    .unwrap();
    loamz_data_server::ai::mlflow::service::forget(&s.app, &securable)
        .await
        .unwrap();
    assert_eq!(calls(&fake, "runs/delete")[0]["run_id"], run);
    let renamed = &calls(&fake, "experiments/update")[0];
    assert_eq!(renamed["experiment_id"], experiment);
    assert!(
        renamed["new_name"]
            .as_str()
            .unwrap()
            .starts_with("deleted-"),
        "{renamed}"
    );
    assert_eq!(
        calls(&fake, "experiments/delete")[0]["experiment_id"],
        experiment
    );
    let left: i64 = sqlx::query("SELECT COUNT(*) AS n FROM mlflow_objects WHERE securable_id = $1")
        .bind(&securable)
        .fetch_one(s.app.db.pool())
        .await
        .unwrap()
        .get("n");
    assert_eq!(left, 0);
}

async fn a_ticket_works_once_only_at_the_workspaces_own_mlflow_address(s: Server, _fake: Shared) {
    let l = lab(&s).await;
    let session = format!("/api/v1/workspaces/{}/mlflow-ui/session", l.ws);
    let at = |ticket: String, host: String| {
        let s = &s;
        async move {
            s.send_with_headers(
                "GET",
                &format!("/mlflow-ui/exchange?ticket={ticket}"),
                None,
                axum::body::Body::empty(),
                &[("x-forwarded-host", host.as_str())],
            )
            .await
        }
    };
    let ticket = || async {
        s.post(&session, &ana(), json!({})).await.json()["ticket"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    // At the right address it works, once.
    let t = ticket().await;
    let first = at(t.clone(), format!("m-{}.data.test", l.ws)).await;
    assert!(
        first.header("set-cookie").starts_with("loamz_ml="),
        "{}",
        first.text()
    );
    assert_eq!(
        at(t, format!("m-{}.data.test", l.ws)).await.status,
        401,
        "used up"
    );
    // Not at the console's own address, nor another workspace's: and a ticket tried in the wrong place is spent.
    let t = ticket().await;
    let console = at(t.clone(), format!("w-{}.data.test", l.ws)).await;
    assert_eq!(console.status, 404, "the console's address cannot hold it");
    assert!(console.header("set-cookie").is_empty());
    assert_eq!(
        at(t, format!("m-{}.data.test", l.ws)).await.status,
        401,
        "spent by the wrong try"
    );
    let t = ticket().await;
    let elsewhere = at(t, "m-00000000-0000-0000-0000-000000000000.data.test".into()).await;
    assert_eq!(elsewhere.status, 404);
    // A made-up ticket, and one for a person who is not here.
    assert_eq!(
        at("mt_nope".into(), format!("m-{}.data.test", l.ws))
            .await
            .status,
        401
    );
    assert_eq!(s.post(&session, &cy(), json!({})).await.status, 404);
    // Only a hash is kept.
    let t = ticket().await;
    let kept: i64 = sqlx::query("SELECT COUNT(*) AS n FROM mlflow_ui_tickets WHERE id_hash = $1")
        .bind(&t)
        .fetch_one(s.app.db.pool())
        .await
        .unwrap()
        .get("n");
    assert_eq!(kept, 0);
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

with_fake!(the_gateway_decides_for_every_request);
with_fake!(dropping_an_experiment_removes_its_runs_upstream_and_frees_its_name);
with_fake!(the_framed_page_answers_only_to_the_persons_cookie_on_their_site);
with_fake!(a_person_may_hold_a_few_sessions_and_signing_out_ends_them_all);
with_fake!(a_ticket_works_once_only_at_the_workspaces_own_mlflow_address);
with_fake!(the_framed_screens_get_reads_with_the_gateways_checks_and_nothing_more);
with_fake!(run_files_are_authorized_counted_and_kept_in_the_catalog);
with_fake!(traces_are_private_to_their_maker_cleaned_and_kept_in_the_catalog);
with_fake!(spans_sent_by_opentelemetry_get_the_same_rules_as_logged_traces);
with_fake!(experiments_are_not_shared_between_workspaces_or_found_by_a_guessed_id);
with_fake!(two_uploads_of_the_same_name_do_not_overlap);
with_fake!(upload_quotas_hold_at_their_exact_edges);
with_fake!(delete_during_upload_cannot_resurrect_a_file);
with_fake!(artifact_routes_are_workspace_scoped_and_require_the_right_token);

#[tokio::test]
async fn without_an_upstream_the_gateway_says_so() {
    let s = common::server(fresh_db(false).await).await;
    let l = lab(&s).await;
    let r = s.get(&l.url("version"), &ana()).await;
    mlflow_error(&r, 503, "TEMPORARILY_UNAVAILABLE");
}
