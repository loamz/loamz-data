//! Logged models and the versions made of them (`ai/mlflow/models.rs`, `registry.rs`, `serve_files.rs`), against a fake upstream `MLflow` that
//! keeps experiments, runs, logged models, registered models and versions in memory and remembers what it was asked. What matters here is
//! what the gateway lets through, what it writes itself, and who gets which answer.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::too_many_lines)]

use crate::common;

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use axum::{
    Json, Router,
    body::Body,
    extract::{Path, Query, State},
    routing::{delete, get, patch, post},
};
use common::{Server, Who, ana, bob, fresh_db};
use serde_json::{Value, json};

#[derive(Default)]
struct Fake {
    experiments: Vec<(String, String)>,
    runs: Vec<(String, String)>,
    /// `MLflow`'s own record of each logged model: `{info, data}`.
    models: Vec<Value>,
    registered: Vec<String>,
    versions: Vec<Value>,
    aliases: Vec<(String, String, String)>,
    seen: Vec<(String, Value)>,
}

type Shared = Arc<Mutex<Fake>>;

fn note(f: &Shared, what: &str, body: &Value) {
    f.lock().unwrap().seen.push((what.into(), body.clone()));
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

fn model_of(f: &Fake, id: &str) -> Option<usize> {
    f.models.iter().position(|m| m["info"]["model_id"] == id)
}

async fn start() -> (String, Shared) {
    let fake: Shared = Arc::default();
    let router = Router::new()
        .route("/version", get(|| async { "3.18.0" }))
        .route(
            "/api/2.0/mlflow/experiments/create",
            post(|State(f): State<Shared>, Json(b): Json<Value>| async move {
                let mut f = f.lock().unwrap();
                let id = (f.experiments.len() + 1).to_string();
                f.experiments.push((id.clone(), b["name"].as_str().unwrap().to_owned()));
                Json(json!({"experiment_id": id}))
            }),
        )
        .route(
            "/api/2.0/mlflow/runs/create",
            post(|State(f): State<Shared>, Json(b): Json<Value>| async move {
                let mut f = f.lock().unwrap();
                let id = format!("{:032x}", f.runs.len() + 1);
                f.runs.push((id.clone(), b["experiment_id"].as_str().unwrap().to_owned()));
                Json(json!({"run": {"info": {"run_id": id, "experiment_id": b["experiment_id"]}}}))
            }),
        )
        .route(
            "/api/2.0/mlflow/runs/outputs",
            post(|State(f): State<Shared>, Json(b): Json<Value>| async move {
                note(&f, "runs/outputs", &b);
                Json(json!({}))
            }),
        )
        .route(
            "/api/2.0/mlflow/runs/log-batch",
            post(|State(f): State<Shared>, Json(b): Json<Value>| async move {
                note(&f, "runs/log-batch", &b);
                Json(json!({}))
            }),
        )
        .route(
            "/api/2.0/mlflow/logged-models",
            post(|State(f): State<Shared>, Json(b): Json<Value>| async move {
                note(&f, "logged-models/create", &b);
                let mut f = f.lock().unwrap();
                let id = format!("m-{:032x}", f.models.len() + 1);
                let exp = b["experiment_id"].as_str().unwrap().to_owned();
                let model = json!({
                    "info": {
                        "model_id": id, "experiment_id": exp, "name": b["name"],
                        "artifact_uri": format!("mlflow-artifacts:/{exp}/models/{id}/artifacts"),
                        "status": "LOGGED_MODEL_PENDING", "source_run_id": b["source_run_id"],
                        "tags": b["tags"],
                    },
                    "data": {"params": b["params"], "metrics": []},
                });
                f.models.push(model.clone());
                Json(json!({"model": model}))
            }),
        )
        .route(
            "/api/2.0/mlflow/logged-models/search",
            post(|State(f): State<Shared>, Json(b): Json<Value>| async move {
                note(&f, "logged-models/search", &b);
                let f = f.lock().unwrap();
                let wanted = b["experiment_ids"].as_array().unwrap().clone();
                // The upstream also holds a model the gateway never made: it must not be passed on.
                let mut all: Vec<Value> = f
                    .models
                    .iter()
                    .filter(|m| wanted.contains(&m["info"]["experiment_id"]))
                    .cloned()
                    .collect();
                all.push(json!({"info": {"model_id": "m-ffff", "experiment_id": wanted[0]}}));
                Json(json!({"models": all}))
            }),
        )
        .route(
            "/api/2.0/mlflow/logged-models/{id}",
            get(|State(f): State<Shared>, Path(id): Path<String>| async move {
                let f = f.lock().unwrap();
                Json(json!({"model": f.models[model_of(&f, &id).unwrap()]}))
            })
            .patch(|State(f): State<Shared>, Path(id): Path<String>, Json(b): Json<Value>| async move {
                note(&f, "logged-models/finalize", &b);
                let mut f = f.lock().unwrap();
                let at = model_of(&f, &id).unwrap();
                f.models[at]["info"]["status"] = json!(if b["status"] == 2 { "LOGGED_MODEL_READY" } else { "LOGGED_MODEL_UPLOAD_FAILED" });
                Json(json!({"model": f.models[at]}))
            })
            .delete(|State(f): State<Shared>, Path(id): Path<String>| async move {
                note(&f, "logged-models/delete", &json!({"model_id": id}));
                Json(json!({}))
            }),
        )
        .route(
            "/api/2.0/mlflow/logged-models/{id}/tags",
            patch(|State(f): State<Shared>, Path(id): Path<String>, Json(b): Json<Value>| async move {
                note(&f, "logged-models/tags", &json!({"model_id": id, "body": b}));
                Json(json!({}))
            }),
        )
        .route(
            "/api/2.0/mlflow/logged-models/{id}/tags/{key}",
            delete(|State(f): State<Shared>, Path((id, key)): Path<(String, String)>| async move {
                note(&f, "logged-models/untag", &json!({"model_id": id, "key": key}));
                Json(json!({}))
            }),
        )
        .route(
            "/api/2.0/mlflow/logged-models/{id}/params",
            post(|State(f): State<Shared>, Path(id): Path<String>, Json(b): Json<Value>| async move {
                note(&f, "logged-models/params", &json!({"model_id": id, "body": b}));
                Json(json!({}))
            }),
        )
        .route(
            "/api/2.0/mlflow/registered-models/create",
            post(|State(f): State<Shared>, Json(b): Json<Value>| async move {
                f.lock().unwrap().registered.push(b["name"].as_str().unwrap().to_owned());
                Json(json!({"registered_model": {"name": b["name"]}}))
            }),
        )
        .route(
            "/api/2.0/mlflow/model-versions/create",
            post(|State(f): State<Shared>, Json(b): Json<Value>| async move {
                note(&f, "model-versions/create", &b);
                let mut f = f.lock().unwrap();
                let n = f.versions.iter().filter(|v| v["name"] == b["name"]).count() + 1;
                let version = json!({
                    "name": b["name"], "version": n.to_string(), "source": b["source"], "run_id": b["run_id"], "status": "READY", "tags": b["tags"],
                });
                f.versions.push(version.clone());
                Json(json!({"model_version": version}))
            }),
        )
        .route(
            "/api/2.0/mlflow/model-versions/get",
            get(|State(f): State<Shared>, Query(q): Query<HashMap<String, String>>| async move {
                let f = f.lock().unwrap();
                let v = f.versions.iter().find(|v| v["name"] == q["name"] && v["version"] == q["version"]).cloned().unwrap();
                Json(json!({"model_version": v}))
            }),
        )
        .route(
            "/api/2.0/mlflow/model-versions/get-download-uri",
            get(|State(f): State<Shared>, Query(q): Query<HashMap<String, String>>| async move {
                let f = f.lock().unwrap();
                let v = f.versions.iter().find(|v| v["name"] == q["name"] && v["version"] == q["version"]).unwrap();
                Json(json!({"artifact_uri": format!("mlflow-artifacts:/elsewhere/{}", v["version"].as_str().unwrap())}))
            }),
        )
        .route(
            "/api/2.0/mlflow/registered-models/alias",
            get(|State(f): State<Shared>, Query(q): Query<HashMap<String, String>>| async move {
                let f = f.lock().unwrap();
                let (_, _, version) = f.aliases.iter().rfind(|a| a.0 == q["name"] && a.1 == q["alias"]).unwrap();
                let v = f.versions.iter().find(|v| v["name"] == q["name"] && v["version"] == *version).cloned().unwrap();
                Json(json!({"model_version": v}))
            })
            .post(|State(f): State<Shared>, Json(b): Json<Value>| async move {
                f.lock().unwrap().aliases.push((
                    b["name"].as_str().unwrap().to_owned(),
                    b["alias"].as_str().unwrap().to_owned(),
                    b["version"].as_str().unwrap().to_owned(),
                ));
                Json(json!({}))
            }),
        )
        .with_state(fake.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    (url, fake)
}

struct Lab {
    ws: String,
    catalog: String,
    /// Where the work is: `ai.main`.
    schema: String,
}

impl Lab {
    fn url(&self, path: &str) -> String {
        format!("/api/v1/workspaces/{}/mlflow/{path}", self.ws)
    }
}

async fn lab(s: &Server) -> Lab {
    let ws = s.acme().await;
    s.assign(&ws, &[&bob()]).await;
    let catalog = s.make(&ws, &ana(), "catalog", "", "ai").await;
    let schema = s.make(&ws, &ana(), "schema", &catalog, "main").await;
    Lab {
        ws,
        catalog,
        schema,
    }
}

fn mlflow_error(r: &common::Reply, status: u16, code: &str) {
    assert_eq!(r.status, status, "{}", r.text());
    assert_eq!(r.json()["error_code"], code, "{}", r.text());
}

fn not_found(r: &common::Reply) {
    mlflow_error(r, 404, "RESOURCE_DOES_NOT_EXIST");
}

async fn experiment(s: &Server, l: &Lab, name: &str) -> String {
    let r = s
        .post(
            &l.url("api/2.0/mlflow/experiments/create"),
            &ana(),
            json!({"name": name}),
        )
        .await;
    assert_eq!(r.status, 200, "{}", r.text());
    r.json()["experiment_id"].as_str().unwrap().to_owned()
}

async fn run_in(s: &Server, l: &Lab, experiment: &str) -> String {
    let r = s
        .post(
            &l.url("api/2.0/mlflow/runs/create"),
            &ana(),
            json!({"experiment_id": experiment}),
        )
        .await;
    assert_eq!(r.status, 200, "{}", r.text());
    r.json()["run"]["info"]["run_id"]
        .as_str()
        .unwrap()
        .to_owned()
}

async fn logged_model(s: &Server, l: &Lab, experiment: &str, run: Option<&str>) -> String {
    let mut body = json!({"experiment_id": experiment, "name": "model", "model_type": "sklearn"});
    if let Some(run) = run {
        body["source_run_id"] = json!(run);
    }
    let r = s
        .post(&l.url("api/2.0/mlflow/logged-models"), &ana(), body)
        .await;
    assert_eq!(r.status, 200, "{}", r.text());
    r.json()["model"]["info"]["model_id"]
        .as_str()
        .unwrap()
        .to_owned()
}

async fn put_file(s: &Server, l: &Lab, who: &Who, path: &str, body: &[u8]) -> common::Reply {
    let length = body.len().to_string();
    s.send_with_header(
        "PUT",
        &l.url(&format!("api/2.0/mlflow-artifacts/artifacts/{path}")),
        Some(&common::token(who)),
        Body::from(body.to_vec()),
        Some(("content-length", length.as_str())),
    )
    .await
}

fn files_of(experiment: &str, model: &str) -> String {
    format!("{experiment}/models/{model}/artifacts")
}

async fn finalize(s: &Server, l: &Lab, who: &Who, model: &str, status: i64) -> common::Reply {
    s.call(
        "PATCH",
        &l.url(&format!("api/2.0/mlflow/logged-models/{model}")),
        who,
        Some(json!({"model_id": model, "status": status})),
    )
    .await
}

/// A logged model with the two files the standard client uploads for a scikit-learn model, finalized READY.
async fn finished_model(s: &Server, l: &Lab, experiment: &str, run: Option<&str>) -> String {
    let id = logged_model(s, l, experiment, run).await;
    let root = files_of(experiment, &id);
    assert_eq!(
        put_file(s, l, &ana(), &format!("{root}/MLmodel"), b"flavors: {}")
            .await
            .status,
        200
    );
    assert_eq!(
        put_file(s, l, &ana(), &format!("{root}/model.pkl"), b"pickled")
            .await
            .status,
        200
    );
    let done = finalize(s, l, &ana(), &id, 2).await;
    assert_eq!(done.status, 200, "{}", done.text());
    id
}

async fn audited(s: &Server, action: &str) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM audit WHERE action = $1")
        .bind(action)
        .fetch_one(s.app.db.pool())
        .await
        .unwrap()
}

async fn securable_of(s: &Server, kind: &str, upstream: &str) -> Option<String> {
    sqlx::query_scalar(
        "SELECT securable_id FROM mlflow_objects WHERE kind = $1 AND upstream_id = $2",
    )
    .bind(kind)
    .bind(upstream)
    .fetch_optional(s.app.db.pool())
    .await
    .unwrap()
}

async fn logged_models_follow_their_experiments_rights(s: Server, fake: Shared) {
    let l = lab(&s).await;
    let hidden_schema = s.make(&l.ws, &ana(), "schema", &l.catalog, "hidden").await;
    let exp = experiment(&s, &l, "ai.main.fare").await;
    let other = experiment(&s, &l, "ai.main.other").await;
    let hidden = experiment(&s, &l, "ai.hidden.secret").await;
    let run = run_in(&s, &l, &exp).await;
    let other_run = run_in(&s, &l, &other).await;
    let create = l.url("api/2.0/mlflow/logged-models");

    // Nobody has been given anything yet but ana: to bob the experiment is not there, so neither is a model of it.
    not_found(
        &s.post(&create, &bob(), json!({"experiment_id": exp, "name": "m"}))
            .await,
    );
    // A run of another experiment, and one that does not exist, are the same answer; nothing reached MLflow.
    for source in [other_run.as_str(), "ffffffffffffffffffffffffffffffff"] {
        not_found(
            &s.post(
                &create,
                &ana(),
                json!({"experiment_id": exp, "source_run_id": source}),
            )
            .await,
        );
    }
    assert!(calls(&fake, "logged-models/create").is_empty());

    // Made by a modifier: only what the client may choose reaches MLflow, and the model is the experiment's in our map.
    let made = s
        .post(
            &create,
            &ana(),
            json!({
                "experiment_id": exp, "name": "fare", "model_type": "sklearn", "source_run_id": run,
                "tags": [{"key": "team", "value": "ml"}], "params": [{"key": "alpha", "value": "0.1"}],
                "artifact_location": "s3://elsewhere/x",
            }),
        )
        .await;
    assert_eq!(made.status, 200, "{}", made.text());
    let id = made.json()["model"]["info"]["model_id"]
        .as_str()
        .unwrap()
        .to_owned();
    let sent = &calls(&fake, "logged-models/create")[0];
    assert!(sent.get("artifact_location").is_none(), "{sent}");
    assert_eq!(sent["source_run_id"], run);
    assert_eq!(sent["tags"][0]["key"], "team");
    assert_eq!(
        securable_of(&s, "logged_model", &id).await,
        securable_of(&s, "experiment", &exp).await,
        "the model is recorded against its experiment"
    );
    assert_eq!(audited(&s, "mlflow.model.create").await, 1);

    // Bob, who has been given nothing, finds none of it: by id, in a search, or by changing it.
    let model = l.url(&format!("api/2.0/mlflow/logged-models/{id}"));
    let search = l.url("api/2.0/mlflow/logged-models/search");
    not_found(&s.get(&model, &bob()).await);
    not_found(
        &s.post(&search, &bob(), json!({"experiment_ids": [exp]}))
            .await,
    );
    not_found(&finalize(&s, &l, &bob(), &id, 2).await);
    not_found(
        &s.call(
            "PATCH",
            &format!("{model}/tags"),
            &bob(),
            Some(json!({"tags": []})),
        )
        .await,
    );
    not_found(
        &s.post(&format!("{model}/params"), &bob(), json!({"params": []}))
            .await,
    );
    not_found(&s.delete(&model, &bob()).await);
    not_found(
        &s.get(&format!("{model}/artifacts/directories"), &bob())
            .await,
    );
    not_found(
        &s.post(
            &l.url("api/2.0/mlflow/runs/outputs"),
            &bob(),
            json!({"run_id": run, "models": []}),
        )
        .await,
    );

    // Another workspace does not know the id.
    let elsewhere = s.workspace(&ana(), common::ACME, "Other").await;
    not_found(
        &s.get(
            &format!("/api/v1/workspaces/{elsewhere}/mlflow/api/2.0/mlflow/logged-models/{id}"),
            &ana(),
        )
        .await,
    );
    assert!(
        calls(&fake, "logged-models/tags").is_empty()
            && calls(&fake, "logged-models/params").is_empty()
    );

    // A reader may look, and no more.
    s.grant(&l.ws, &ana(), &l.schema, "user:bob", "reader")
        .await;
    let seen = s.get(&model, &bob()).await;
    assert_eq!(seen.status, 200, "{}", seen.text());
    assert_eq!(seen.json()["model"]["info"]["name"], "fare");
    let found = s
        .post(&search, &bob(), json!({"experiment_ids": [exp, other]}))
        .await;
    assert_eq!(found.status, 200, "{}", found.text());
    let ids: Vec<_> = found.json()["models"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["info"]["model_id"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(
        ids,
        std::slice::from_ref(&id),
        "a model MLflow holds that the gateway never made is not passed on"
    );
    // Naming an experiment the caller may not read makes the whole search not there.
    not_found(
        &s.post(&search, &bob(), json!({"experiment_ids": [exp, hidden]}))
            .await,
    );
    assert_eq!(
        s.post(&search, &ana(), json!({"experiment_ids": [exp, hidden]}))
            .await
            .status,
        200
    );
    mlflow_error(
        &s.post(&create, &bob(), json!({"experiment_id": exp, "name": "m"}))
            .await,
        403,
        "PERMISSION_DENIED",
    );
    mlflow_error(
        &finalize(&s, &l, &bob(), &id, 2).await,
        403,
        "PERMISSION_DENIED",
    );
    mlflow_error(
        &s.call(
            "PATCH",
            &format!("{model}/tags"),
            &bob(),
            Some(json!({"tags": []})),
        )
        .await,
        403,
        "PERMISSION_DENIED",
    );
    mlflow_error(&s.delete(&model, &bob()).await, 403, "PERMISSION_DENIED");
    assert!(calls(&fake, "logged-models/finalize").is_empty());

    // A modifier changes tags and params; each is in the audit log, and a tag's name is one plain segment.
    s.grant(&l.ws, &ana(), &l.schema, "user:bob", "contributor")
        .await;
    let tagged = s
        .call(
            "PATCH",
            &format!("{model}/tags"),
            &bob(),
            Some(json!({"tags": [{"key": "stage", "value": "dev"}]})),
        )
        .await;
    assert_eq!(tagged.status, 200, "{}", tagged.text());
    assert_eq!(calls(&fake, "logged-models/tags")[0]["model_id"], id);
    assert_eq!(
        s.delete(&format!("{model}/tags/mlflow.note"), &bob())
            .await
            .status,
        200
    );
    assert_eq!(calls(&fake, "logged-models/untag")[0]["key"], "mlflow.note");
    assert_eq!(
        s.post(
            &format!("{model}/params"),
            &bob(),
            json!({"params": [{"key": "k", "value": "v"}]})
        )
        .await
        .status,
        200
    );
    assert_eq!(
        calls(&fake, "logged-models/params")[0]["body"]["model_id"],
        id
    );
    assert_eq!(
        s.delete(&format!("{model}/tags/a%2Fb"), &bob())
            .await
            .status,
        404
    );
    assert_eq!(calls(&fake, "logged-models/untag").len(), 1);
    assert_eq!(audited(&s, "mlflow.model.tag").await, 1);
    assert_eq!(audited(&s, "mlflow.model.untag").await, 1);
    assert_eq!(audited(&s, "mlflow.model.params").await, 1);

    // Only 2 (READY) and 3 (failed) finalize a model.
    mlflow_error(
        &finalize(&s, &l, &ana(), &id, 1).await,
        400,
        "INVALID_PARAMETER_VALUE",
    );
    mlflow_error(
        &s.call(
            "PATCH",
            &model,
            &ana(),
            Some(json!({"model_id": "m-ab", "status": 2})),
        )
        .await,
        400,
        "INVALID_PARAMETER_VALUE",
    );

    // A run says which models it made, and a metric names a model: only models of the run's own experiment.
    let other_model = logged_model(&s, &l, &other, None).await;
    let outputs = l.url("api/2.0/mlflow/runs/outputs");
    not_found(
        &s.post(
            &outputs,
            &ana(),
            json!({"run_id": run, "models": [{"model_id": other_model, "step": 0}]}),
        )
        .await,
    );
    assert_eq!(
        s.post(
            &outputs,
            &ana(),
            json!({"run_id": run, "models": [{"model_id": id, "step": 0}]})
        )
        .await
        .status,
        200
    );
    assert_eq!(calls(&fake, "runs/outputs").len(), 1);
    let batch = l.url("api/2.0/mlflow/runs/log-batch");
    not_found(&s.post(&batch, &ana(), json!({"run_id": run, "metrics": [{"key": "rmse", "value": 1.0, "model_id": other_model}]})).await);
    assert_eq!(
        s.post(
            &batch,
            &ana(),
            json!({"run_id": run, "metrics": [{"key": "rmse", "value": 1.0, "model_id": id}]})
        )
        .await
        .status,
        200
    );
    assert_eq!(calls(&fake, "runs/log-batch").len(), 1);
    let _ = hidden_schema;
}

async fn a_models_files_are_kept_in_the_catalog_and_stop_changing_when_it_is_ready(
    s: Server,
    fake: Shared,
) {
    let l = lab(&s).await;
    let exp = experiment(&s, &l, "ai.main.fare").await;
    let id = logged_model(&s, &l, &exp, None).await;
    let root = files_of(&exp, &id);
    let listing = |path: &str| l.url(&format!("api/2.0/mlflow-artifacts/artifacts?path={path}"));

    // The files go where a run's do, with a run's quotas, under models/<m-id>/; bob sees none of it.
    assert_eq!(
        put_file(
            &s,
            &l,
            &ana(),
            &format!("{root}/model/MLmodel"),
            b"flavors: {}"
        )
        .await
        .status,
        200
    );
    // MLflow with workspaces of its own puts `workspaces/<id>/` before the experiment in the addresses it gives a client: this workspace's is
    // the same file, another's is not there.
    let scoped = format!("workspaces/{}/{root}/model/model.pkl", l.ws);
    assert_eq!(
        put_file(&s, &l, &ana(), &scoped, b"pickled").await.status,
        200
    );
    for wrong in [
        format!("workspaces/other/{root}/model/x.pkl"),
        format!("workspaces/{}x/{root}/model/x.pkl", l.ws),
    ] {
        assert_eq!(put_file(&s, &l, &ana(), &wrong, b"no").await.status, 404);
    }
    let key: String = sqlx::query_scalar(
        "SELECT key FROM mlflow_artifacts WHERE run_id = $1 AND path = 'model/MLmodel'",
    )
    .bind(&id)
    .fetch_one(s.app.db.pool())
    .await
    .unwrap();
    assert_eq!(key, format!("mlflow/{exp}/models/{id}/model/MLmodel"));
    assert_eq!(audited(&s, "mlflow.artifact.write").await, 2);
    let listed = s.get(&listing(&format!("{root}/model")), &ana()).await;
    assert_eq!(listed.status, 200, "{}", listed.text());
    assert_eq!(listed.json()["files"].as_array().unwrap().len(), 2);
    let read = s
        .get(
            &l.url(&format!(
                "api/2.0/mlflow-artifacts/artifacts/{root}/model/model.pkl"
            )),
            &ana(),
        )
        .await;
    assert_eq!(read.text(), "pickled");
    let by_scope = s
        .get(
            &l.url(&format!("api/2.0/mlflow-artifacts/artifacts/{scoped}")),
            &ana(),
        )
        .await;
    assert_eq!(by_scope.text(), "pickled");
    let scoped_dir = format!("workspaces/{}/{root}/model", l.ws);
    let in_scope = s.get(&listing(&scoped_dir), &ana()).await;
    assert_eq!(in_scope.json()["files"].as_array().unwrap().len(), 2);
    not_found(&s.get(&listing(&root), &bob()).await);
    assert_eq!(
        put_file(&s, &l, &bob(), &format!("{root}/x"), b"no")
            .await
            .status,
        404
    );
    // Not another experiment's, and not a model that does not exist.
    let other = experiment(&s, &l, "ai.main.other").await;
    for wrong in [
        format!("{other}/models/{id}/artifacts/MLmodel"),
        format!("{exp}/models/m-0f/artifacts/MLmodel"),
    ] {
        assert_eq!(
            put_file(&s, &l, &ana(), &wrong, b"x").await.status,
            404,
            "{wrong}"
        );
    }
    // One file at a time is not deleted; the model is.
    let one = l.url(&format!(
        "api/2.0/mlflow-artifacts/artifacts/{root}/model/model.pkl"
    ));
    assert_eq!(s.delete(&one, &ana()).await.status, 400);

    // The model's files, listed the way MLflow lists them.
    let dirs = s
        .get(&l.url(&format!("api/2.0/mlflow/logged-models/{id}/artifacts/directories?artifact_directory_path=model")), &ana())
        .await;
    assert_eq!(dirs.status, 200, "{}", dirs.text());
    let names: Vec<_> = dirs.json()["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["path"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(names, ["model/MLmodel", "model/model.pkl"]);

    // READY needs the description at the root, and not while a file is arriving.
    let status = |r: common::Reply| (r.status, r.json()["error_code"].as_str().map(str::to_owned));
    assert_eq!(
        status(finalize(&s, &l, &ana(), &id, 2).await).0,
        400,
        "MLmodel is not at the root yet"
    );
    assert_eq!(
        put_file(&s, &l, &ana(), &format!("{root}/MLmodel"), b"flavors: {}")
            .await
            .status,
        200
    );
    sqlx::query("INSERT INTO mlflow_uploads (id, org_id, workspace_id, run_id, path, folder, temp, bytes, state, by_whom, created_ms, expires_ms) VALUES ('u1', 'o', $1, $2, 'late.bin', 'f', 't', 1, 'reserved', 'x', 0, 9999999999999)")
        .bind(&l.ws)
        .bind(&id)
        .execute(s.app.db.pool())
        .await
        .unwrap();
    assert_eq!(
        status(finalize(&s, &l, &ana(), &id, 2).await).0,
        400,
        "a file is still arriving"
    );
    assert!(calls(&fake, "logged-models/finalize").is_empty());
    sqlx::query("DELETE FROM mlflow_uploads WHERE id = 'u1'")
        .execute(s.app.db.pool())
        .await
        .unwrap();

    // Ready: our mark and the audit entry, then MLflow is told. Saying it again is fine; saying "failed" after is not.
    let done = finalize(&s, &l, &ana(), &id, 2).await;
    assert_eq!(done.status, 200, "{}", done.text());
    assert_eq!(done.json()["model"]["info"]["status"], "LOGGED_MODEL_READY");
    assert_eq!(finalize(&s, &l, &ana(), &id, 2).await.status, 200);
    assert_eq!(calls(&fake, "logged-models/finalize").len(), 2);
    assert_eq!(audited(&s, "mlflow.model.finalize").await, 2);
    assert_eq!(finalize(&s, &l, &ana(), &id, 3).await.status, 400);

    // A READY model takes no more files and cannot be deleted by itself: a version may name it.
    for path in ["MLmodel", "late.bin", "model/model.pkl"] {
        let late = put_file(&s, &l, &ana(), &format!("{root}/{path}"), b"changed").await;
        mlflow_error(&late, 400, "INVALID_PARAMETER_VALUE");
    }
    assert_eq!(
        s.get(
            &l.url(&format!(
                "api/2.0/mlflow-artifacts/artifacts/{root}/model/model.pkl"
            )),
            &ana()
        )
        .await
        .text(),
        "pickled"
    );
    mlflow_error(
        &s.delete(
            &l.url(&format!("api/2.0/mlflow/logged-models/{id}")),
            &ana(),
        )
        .await,
        400,
        "INVALID_PARAMETER_VALUE",
    );

    // An open model can be deleted: its files, its rows and MLflow's record all go, and it is in the audit log.
    let open = logged_model(&s, &l, &exp, None).await;
    assert_eq!(
        put_file(
            &s,
            &l,
            &ana(),
            &format!("{}/MLmodel", files_of(&exp, &open)),
            b"x"
        )
        .await
        .status,
        200
    );
    let gone = s
        .delete(
            &l.url(&format!("api/2.0/mlflow/logged-models/{open}")),
            &ana(),
        )
        .await;
    assert_eq!(gone.status, 200, "{}", gone.text());
    assert_eq!(calls(&fake, "logged-models/delete")[0]["model_id"], open);
    // One entry when the model is closed, one when it is gone.
    assert_eq!(audited(&s, "mlflow.model.delete").await, 2);
    assert_eq!(securable_of(&s, "logged_model", &open).await, None);
    let left: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM mlflow_artifacts WHERE run_id = $1")
        .bind(&open)
        .fetch_one(s.app.db.pool())
        .await
        .unwrap();
    assert_eq!(left, 0);
    not_found(
        &s.get(
            &l.url(&format!("api/2.0/mlflow/logged-models/{open}")),
            &ana(),
        )
        .await,
    );

    // Dropping the experiment takes the READY model with it: its files, rows and its record in MLflow.
    let securable = securable_of(&s, "experiment", &exp).await.unwrap();
    loamz_data_server::ai::mlflow::service::forget(&s.app, &securable)
        .await
        .unwrap();
    assert!(
        calls(&fake, "logged-models/delete")
            .iter()
            .any(|c| c["model_id"] == id)
    );
    let rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM mlflow_artifacts WHERE run_id = $1")
        .bind(&id)
        .fetch_one(s.app.db.pool())
        .await
        .unwrap();
    assert_eq!(rows, 0);
    assert_eq!(securable_of(&s, "logged_model", &id).await, None);
    assert_eq!(securable_of(&s, "logged_model_ready", &id).await, None);
}

async fn a_version_is_made_only_of_a_finished_model_and_points_where_the_server_says(
    s: Server,
    fake: Shared,
) {
    let l = lab(&s).await;
    // The experiment is in its own schema; the registered model is in `ai.main`.
    let lab_schema = s.make(&l.ws, &ana(), "schema", &l.catalog, "lab").await;
    let exp = experiment(&s, &l, "ai.lab.fare").await;
    let run = run_in(&s, &l, &exp).await;
    let registry = l.url("api/2.0/mlflow/registered-models/create");
    assert_eq!(
        s.post(&registry, &ana(), json!({"name": "ai.main.fare_model"}))
            .await
            .status,
        200
    );
    let versions = l.url("api/2.0/mlflow/model-versions/create");
    let upstream_name = format!("{}.ai.main.fare_model", l.ws);

    // Without a logged model there is no version: not a path, not a run, not a made-up id.
    for body in [
        json!({"name": "ai.main.fare_model", "source": "dummy-source"}),
        json!({"name": "ai.main.fare_model", "source": "/etc/passwd"}),
        json!({"name": "ai.main.fare_model", "source": format!("runs:/{run}/model"), "run_id": run}),
        json!({"name": "ai.main.fare_model", "source": "s3://elsewhere/model"}),
        json!({"name": "ai.main.fare_model", "source": "models:/ai.main.other/1"}),
        json!({"name": "ai.main.fare_model", "source": "models:/m-0f", "model_id": "m-0e"}),
        json!({"name": "ai.main.fare_model", "tags": [{"key": "mlflow.prompt.is_prompt", "value": "true"}], "model_id": "m-0f"}),
    ] {
        let r = s.post(&versions, &ana(), body.clone()).await;
        assert!(r.status == 400 || r.status == 404, "{body}: {}", r.text());
    }
    // A model that does not exist is not there.
    not_found(
        &s.post(
            &versions,
            &ana(),
            json!({"name": "ai.main.fare_model", "source": "models:/m-0f", "model_id": "m-0f"}),
        )
        .await,
    );
    // One that is still open has no version yet.
    let open = logged_model(&s, &l, &exp, Some(&run)).await;
    mlflow_error(
        &s.post(&versions, &ana(), json!({"name": "ai.main.fare_model", "source": format!("models:/{open}"), "model_id": open})).await,
        400,
        "INVALID_PARAMETER_VALUE",
    );
    assert!(calls(&fake, "model-versions/create").is_empty());

    // A finished one has: the client names it by model_id and source; what is kept is written here, with the model's own run.
    let done = finished_model(&s, &l, &exp, Some(&run)).await;
    let sent = json!({
        "name": "ai.main.fare_model", "source": format!("models:/{done}"), "model_id": done,
        "run_id": "00000000000000000000000000000bad", "run_link": "https://elsewhere/run", "tags": [{"key": "a", "value": "b"}],
    });
    // Bob can change the registered model but not read the experiment: to him the logged model is not there.
    s.grant(&l.ws, &ana(), &l.schema, "user:bob", "contributor")
        .await;
    let mut as_bob = sent.clone();
    as_bob["name"] = json!("ai.main.fare_model");
    not_found(&s.post(&versions, &bob(), as_bob).await);
    assert!(calls(&fake, "model-versions/create").is_empty());
    // Cy may read the experiment and the registered model but not change it: refused, and the experiment is not what refused her.
    s.assign(&l.ws, &[&common::cy()]).await;
    s.grant(&l.ws, &ana(), &lab_schema, "user:cy", "reader")
        .await;
    s.grant(&l.ws, &ana(), &l.schema, "user:cy", "reader").await;
    mlflow_error(
        &s.post(&versions, &common::cy(), sent.clone()).await,
        403,
        "PERMISSION_DENIED",
    );

    let made = s.post(&versions, &ana(), sent).await;
    assert_eq!(made.status, 200, "{}", made.text());
    assert_eq!(made.json()["model_version"]["name"], "ai.main.fare_model");
    assert_eq!(made.json()["model_version"]["version"], "1");
    let kept = &calls(&fake, "model-versions/create")[0];
    assert_eq!(kept["name"], upstream_name);
    assert_eq!(kept["source"], format!("models:/{done}"));
    assert_eq!(kept["model_id"], done);
    assert_eq!(kept["run_id"], run, "the model's own run, not the client's");
    assert!(kept.get("run_link").is_none(), "{kept}");
    assert_eq!(kept["tags"][0]["key"], "a");
    assert_eq!(audited(&s, "mlflow.version.create").await, 1);

    // The source may also be the only thing the client names.
    let again = s
        .post(
            &versions,
            &ana(),
            json!({"name": "ai.main.fare_model", "source": format!("models:/{done}")}),
        )
        .await;
    assert_eq!(again.json()["model_version"]["version"], "2");

    // Where a version loads from: cy (reader of both) is told the model, others are told nothing.
    let uri =
        l.url("api/2.0/mlflow/model-versions/get-download-uri?name=ai.main.fare_model&version=1");
    let got = s.get(&uri, &common::cy()).await;
    assert_eq!(got.status, 200, "{}", got.text());
    assert_eq!(got.json()["artifact_uri"], format!("models:/{done}"));
    assert_eq!(s.get(&uri, &common::person("stranger")).await.status, 404);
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

async fn agent(s: &Server, method: &str, url: &str, secret: &str) -> common::Reply {
    s.send(method, url, Some(secret), Body::empty()).await
}

async fn a_serve_run_gets_the_files_of_one_version_and_nothing_else(s: Server, fake: Shared) {
    let l = lab(&s).await;
    let exp = experiment(&s, &l, "ai.main.fare").await;
    let registry = l.url("api/2.0/mlflow/registered-models/create");
    assert_eq!(
        s.post(&registry, &ana(), json!({"name": "ai.main.fare_model"}))
            .await
            .status,
        200
    );
    let versions = l.url("api/2.0/mlflow/model-versions/create");
    let alias = l.url("api/2.0/mlflow/registered-models/alias");
    let first = finished_model(&s, &l, &exp, None).await;
    let second = {
        let id = logged_model(&s, &l, &exp, None).await;
        let root = files_of(&exp, &id);
        assert_eq!(
            put_file(&s, &l, &ana(), &format!("{root}/MLmodel"), b"second")
                .await
                .status,
            200
        );
        // The standard client names the status, not its number.
        let by_name = s
            .call(
                "PATCH",
                &l.url(&format!("api/2.0/mlflow/logged-models/{id}")),
                &ana(),
                Some(json!({"model_id": id, "status": "LOGGED_MODEL_READY"})),
            )
            .await;
        assert_eq!(by_name.status, 200, "{}", by_name.text());
        assert_eq!(
            calls(&fake, "logged-models/finalize").last().unwrap()["status"],
            2
        );
        id
    };
    for model in [&first, &second] {
        let r = s
            .post(
                &versions,
                &ana(),
                json!({"name": "ai.main.fare_model", "model_id": model}),
            )
            .await;
        assert_eq!(r.status, 200, "{}", r.text());
    }
    assert_eq!(
        s.post(
            &alias,
            &ana(),
            json!({"name": "ai.main.fare_model", "alias": "champion", "version": "1"})
        )
        .await
        .status,
        200
    );

    // An endpoint that serves the alias on its own compute, started and ready.
    let root = format!("/api/v1/workspaces/{}", l.ws);
    let made = s
        .post(
            &format!("{root}/securables"),
            &ana(),
            json!({"kind": "endpoint", "parent_id": l.schema, "name": "fare_api", "definition": {
                "model": "ai.main.fare_model", "alias": "champion", "compute": "model worker", "idle_minutes": 1}}),
        )
        .await;
    assert_eq!(made.status, 201, "{}", made.text());
    let endpoint = format!("{root}/serving/{}", made.json()["id"].as_str().unwrap());
    let secret = online_agent(&s, &l.ws, "model worker").await;
    let other = online_agent(&s, &l.ws, "other worker").await;
    assert_eq!(
        s.post(&format!("{endpoint}/start"), &ana(), json!({}))
            .await
            .status,
        200
    );
    let leased = agent(&s, "POST", "/api/v1/agent/lease?wait_s=1", &secret).await;
    assert_eq!(leased.status, 200, "{}", leased.text());
    let run = leased.json()["run"]["id"].as_str().unwrap().to_owned();
    let files = format!("/api/v1/agent/serve/{run}/files");

    // Only this agent, with its own secret, for its own run: no secret, a person's token, another agent, another run.
    assert_eq!(s.send("GET", &files, None, Body::empty()).await.status, 401);
    assert_eq!(s.get(&files, &ana()).await.status, 401);
    assert_eq!(agent(&s, "GET", &files, &other).await.status, 404);
    assert_eq!(
        agent(&s, "GET", "/api/v1/agent/serve/nosuchrun/files", &secret)
            .await
            .status,
        404
    );
    assert!(calls(&fake, "model-versions/create").len() == 2);

    // The alias becomes version 1 at the first call, and the status says so.
    let listed = agent(&s, "GET", &files, &secret).await;
    assert_eq!(listed.status, 200, "{}", listed.text());
    assert_eq!(
        listed.json(),
        json!({"version": "1", "logged_model": first, "files": [{"path": "MLmodel", "size": 11}, {"path": "model.pkl", "size": 7}]})
    );
    assert_eq!(s.get(&endpoint, &ana()).await.json()["served_version"], "1");

    // The alias moves; this run keeps the version it began with, for the list and for every file.
    assert_eq!(
        s.post(
            &alias,
            &ana(),
            json!({"name": "ai.main.fare_model", "alias": "champion", "version": "2"})
        )
        .await
        .status,
        200
    );
    assert_eq!(
        agent(&s, "GET", &files, &secret).await.json()["version"],
        "1"
    );
    let file = agent(&s, "GET", &format!("{files}/model.pkl"), &secret).await;
    assert_eq!(file.status, 200, "{}", file.text());
    assert_eq!(file.text(), "pickled");
    assert_eq!(
        agent(&s, "GET", &format!("{files}/MLmodel"), &secret)
            .await
            .text(),
        "flavors: {}"
    );
    assert_eq!(audited(&s, "serving.model.read").await, 2);
    let target: String = sqlx::query_scalar(
        "SELECT target FROM audit WHERE action = 'serving.model.read' ORDER BY seq LIMIT 1",
    )
    .fetch_one(s.app.db.pool())
    .await
    .unwrap();
    assert!(
        target.contains(&first) && target.contains("version 1") && target.contains("model.pkl"),
        "{target}"
    );
    assert_eq!(audited(&s, "serving.version").await, 1);

    // Only the model's files: no such file, no way out of the folder, no other agent.
    for path in [
        "nothing.bin",
        "../MLmodel",
        "%2e%2e/MLmodel",
        "a//b",
        "dir/",
        ".hidden/..",
    ] {
        let r = agent(&s, "GET", &format!("{files}/{path}"), &secret).await;
        assert_eq!(r.status, 404, "{path}: {}", r.text());
    }
    assert_eq!(
        agent(&s, "GET", &format!("{files}/model.pkl"), &other)
            .await
            .status,
        404
    );
    assert_eq!(
        audited(&s, "serving.model.read").await,
        2,
        "a refused read is not a read"
    );

    // When the run is stopped, there is nothing to fetch.
    assert_eq!(
        s.post(&format!("{endpoint}/stop"), &ana(), json!({}))
            .await
            .status,
        200
    );
    assert_eq!(agent(&s, "GET", &files, &secret).await.status, 404);
    assert_eq!(
        agent(&s, "GET", &format!("{files}/model.pkl"), &secret)
            .await
            .status,
        404
    );
}

macro_rules! both {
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

both!(logged_models_follow_their_experiments_rights);
both!(a_models_files_are_kept_in_the_catalog_and_stop_changing_when_it_is_ready);
both!(a_version_is_made_only_of_a_finished_model_and_points_where_the_server_says);
both!(a_serve_run_gets_the_files_of_one_version_and_nothing_else);
