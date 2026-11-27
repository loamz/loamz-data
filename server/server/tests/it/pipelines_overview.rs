//! Pipelines overview API tests (proposal 0014 addendum):
//! list with status, runs with steps and `loamz_run_id`, trigger, cancel, retry step, pause and resume,
//! SELECT for reads, EXECUTE for writes, 404 for invisible, 409 when paused, agent tokens, and audit.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    clippy::doc_markdown,
    clippy::type_complexity,
    clippy::collapsible_if,
    clippy::assigning_clones
)]

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use axum::{
    Json, Router,
    extract::{Path, State},
    http::StatusCode,
    routing::{get, patch, post},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::common::{Server, ana, bob, fresh_db, server_with_airflow, zed};
use loamz_data_server::compute::pipelines::model::dag_id;
use loamz_lake::sql::Db;

const AIRFLOW_KEY: &str =
    "test-airflow-jwt-secret-key-must-be-long-enough-for-hs512-testing-1234567890";

macro_rules! both {
    ($name:ident) => {
        mod $name {
            use super::*;
            #[tokio::test]
            async fn sqlite() {
                super::$name(fresh_db(false).await).await;
            }
            #[tokio::test]
            #[ignore = "needs LOAMZ_TEST_POSTGRES_URL"]
            async fn postgres() {
                super::$name(fresh_db(true).await).await;
            }
        }
    };
}

#[derive(Clone, Default)]
pub(crate) struct FakeAirflowState {
    pub(crate) dags: Arc<Mutex<HashMap<String, FakeDag>>>,
    pub(crate) runs: Arc<Mutex<HashMap<String, Vec<FakeDagRun>>>>,
    pub(crate) task_instances: Arc<Mutex<HashMap<(String, String), Vec<FakeTaskInstance>>>>,
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct FakeDag {
    pub(crate) dag_id: String,
    pub(crate) is_paused: bool,
    pub(crate) next_dagrun_run_after: Option<String>,
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct FakeDagRun {
    pub(crate) dag_id: String,
    pub(crate) dag_run_id: String,
    pub(crate) state: String,
    pub(crate) run_type: String,
    pub(crate) triggered_by: Option<String>,
    pub(crate) start_date: Option<String>,
    pub(crate) end_date: Option<String>,
    pub(crate) duration: Option<f64>,
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct FakeTaskInstance {
    pub(crate) task_id: String,
    pub(crate) state: Option<String>,
    pub(crate) try_number: u64,
    pub(crate) start_date: Option<String>,
    pub(crate) end_date: Option<String>,
}

pub(crate) async fn start_fake_airflow() -> (String, FakeAirflowState) {
    let state = FakeAirflowState::default();

    let app = Router::new()
        .route(
            "/api/v2/dags",
            get(|State(st): State<FakeAirflowState>| async move {
                let dags: Vec<Value> = st
                    .dags
                    .lock()
                    .unwrap()
                    .values()
                    .map(|d| {
                        json!({
                            "dag_id": d.dag_id,
                            "is_paused": d.is_paused,
                            "next_dagrun_run_after": d.next_dagrun_run_after,
                        })
                    })
                    .collect();
                Json(json!({ "dags": dags, "total_entries": dags.len() }))
            }),
        )
        .route(
            "/api/v2/dags/{dag_id}",
            get(
                |State(st): State<FakeAirflowState>, Path(dag_id): Path<String>| async move {
                    let dags = st.dags.lock().unwrap();
                    if let Some(d) = dags.get(&dag_id) {
                        (
                            StatusCode::OK,
                            Json(json!({
                                "dag_id": d.dag_id,
                                "is_paused": d.is_paused,
                                "next_dagrun_run_after": d.next_dagrun_run_after,
                            })),
                        )
                    } else {
                        (
                            StatusCode::NOT_FOUND,
                            Json(json!({ "detail": "not found" })),
                        )
                    }
                },
            )
            .patch(
                |State(st): State<FakeAirflowState>,
                 Path(dag_id): Path<String>,
                 Json(body): Json<Value>| async move {
                    let mut dags = st.dags.lock().unwrap();
                    if let Some(d) = dags.get_mut(&dag_id) {
                        if let Some(paused) = body["is_paused"].as_bool() {
                            d.is_paused = paused;
                        }
                        (
                            StatusCode::OK,
                            Json(json!({
                                "dag_id": d.dag_id,
                                "is_paused": d.is_paused,
                            })),
                        )
                    } else {
                        (
                            StatusCode::NOT_FOUND,
                            Json(json!({ "detail": "not found" })),
                        )
                    }
                },
            )
            .delete(
                |State(st): State<FakeAirflowState>, Path(dag_id): Path<String>| async move {
                    st.dags.lock().unwrap().remove(&dag_id);
                    st.runs.lock().unwrap().remove(&dag_id);
                    (StatusCode::NO_CONTENT, Json(json!({})))
                },
            ),
        )
        .route(
            "/api/v2/dags/~/dagRuns",
            get(|State(st): State<FakeAirflowState>| async move {
                let runs_guard = st.runs.lock().unwrap();
                let mut all_runs = Vec::new();
                for runs in runs_guard.values() {
                    for r in runs {
                        all_runs.push(json!({
                            "dag_id": r.dag_id,
                            "dag_run_id": r.dag_run_id,
                            "state": r.state,
                            "run_type": r.run_type,
                            "triggered_by": r.triggered_by,
                            "start_date": r.start_date,
                            "end_date": r.end_date,
                            "duration": r.duration,
                        }));
                    }
                }
                Json(json!({ "dag_runs": all_runs, "total_entries": all_runs.len() }))
            }),
        )
        .route(
            "/api/v2/dags/{dag_id}/dagRuns",
            get(
                |State(st): State<FakeAirflowState>, Path(dag_id): Path<String>| async move {
                    let runs = st.runs.lock().unwrap();
                    let list = runs.get(&dag_id).cloned().unwrap_or_default();
                    let runs_val: Vec<Value> = list
                        .into_iter()
                        .map(|r| {
                            json!({
                                "dag_id": r.dag_id,
                                "dag_run_id": r.dag_run_id,
                                "state": r.state,
                                "run_type": r.run_type,
                                "triggered_by": r.triggered_by,
                                "start_date": r.start_date,
                                "end_date": r.end_date,
                                "duration": r.duration,
                            })
                        })
                        .collect();
                    Json(json!({ "dag_runs": runs_val, "total_entries": runs_val.len() }))
                },
            )
            .post(
                |State(st): State<FakeAirflowState>,
                 Path(dag_id): Path<String>,
                 Json(_body): Json<Value>| async move {
                    let run_id = format!("manual__{}", loamz_data_server::kernel::now_ms());
                    let new_run = FakeDagRun {
                        dag_id: dag_id.clone(),
                        dag_run_id: run_id.clone(),
                        state: "queued".into(),
                        run_type: "manual".into(),
                        triggered_by: Some("rest_api".into()),
                        start_date: Some("2026-11-15T14:00:00+00:00".into()),
                        end_date: None,
                        duration: None,
                    };
                    st.runs
                        .lock()
                        .unwrap()
                        .entry(dag_id.clone())
                        .or_default()
                        .insert(0, new_run);

                    (
                        StatusCode::CREATED,
                        Json(json!({ "dag_run_id": run_id, "state": "queued" })),
                    )
                },
            ),
        )
        .route(
            "/api/v2/dags/{dag_id}/dagRuns/{dag_run_id}",
            patch(
                |State(st): State<FakeAirflowState>,
                 Path((dag_id, run_id)): Path<(String, String)>,
                 Json(body): Json<Value>| async move {
                    let mut runs = st.runs.lock().unwrap();
                    if let Some(list) = runs.get_mut(&dag_id) {
                        if let Some(r) = list.iter_mut().find(|r| r.dag_run_id == run_id) {
                            if let Some(state) = body["state"].as_str() {
                                r.state = state.to_owned();
                            }
                            return (
                                StatusCode::OK,
                                Json(json!({ "dag_run_id": run_id, "state": r.state })),
                            );
                        }
                    }
                    (
                        StatusCode::NOT_FOUND,
                        Json(json!({ "detail": "not found" })),
                    )
                },
            ),
        )
        .route(
            "/api/v2/dags/{dag_id}/dagRuns/{dag_run_id}/taskInstances",
            get(
                |State(st): State<FakeAirflowState>,
                 Path((dag_id, run_id)): Path<(String, String)>| async move {
                    let tis = st.task_instances.lock().unwrap();
                    let list = tis.get(&(dag_id, run_id)).cloned().unwrap_or_default();
                    let val: Vec<Value> = list
                        .into_iter()
                        .map(|t| {
                            json!({
                                "task_id": t.task_id,
                                "state": t.state,
                                "try_number": t.try_number,
                                "start_date": t.start_date,
                                "end_date": t.end_date,
                            })
                        })
                        .collect();
                    Json(json!({ "task_instances": val }))
                },
            ),
        )
        .route(
            "/api/v2/dags/{dag_id}/clearTaskInstances",
            post(
                |State(st): State<FakeAirflowState>,
                 Path(dag_id): Path<String>,
                 Json(body): Json<Value>| async move {
                    let run_id = body["dag_run_id"].as_str().unwrap_or_default().to_owned();
                    let mut tis = st.task_instances.lock().unwrap();
                    if let Some(tasks) = tis.get_mut(&(dag_id, run_id)) {
                        if let Some(task_ids) = body["task_ids"].as_array() {
                            let ids: Vec<&str> =
                                task_ids.iter().filter_map(|v| v.as_str()).collect();
                            for t in tasks.iter_mut() {
                                if ids.contains(&t.task_id.as_str()) {
                                    t.state = None; // cleared
                                }
                            }
                        }
                    }
                    (StatusCode::OK, Json(json!({ "task_instances": [] })))
                },
            ),
        )
        .with_state(state.clone());

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    (format!("http://127.0.0.1:{}", addr.port()), state)
}

fn sample_definition() -> Value {
    json!({
        "description": "daily orders ETL",
        "schedule": "0 2 * * *",
        "steps": [
            {"id": "extract", "kind": "sql", "sql": "SELECT 1"},
            {"id": "transform", "kind": "sql", "sql": "SELECT 2", "needs": ["extract"], "retries": 1}
        ]
    })
}

async fn make_test_pipeline(s: &Server, ws: &str, schema: &str, name: &str) -> String {
    let made = s
        .post(
            &format!("/api/v1/workspaces/{ws}/securables"),
            &ana(),
            json!({
                "kind": "pipeline",
                "parent_id": schema,
                "name": name,
                "definition": sample_definition()
            }),
        )
        .await;
    assert_eq!(made.status, 201, "{}", made.text());
    made.json()["id"].as_str().unwrap().to_owned()
}

// ---- Tests --------------------------------------------------------------------------------------------------------

async fn pipelines_overview_list_runs_and_details(db: Db) {
    let (af_url, af_state) = start_fake_airflow().await;
    let s = server_with_airflow(db, af_url, AIRFLOW_KEY).await;

    let ws = s.acme().await;
    s.assign(&ws, &[&bob()]).await;
    let catalog = s.make(&ws, &ana(), "catalog", "", "etl").await;
    let schema = s.make(&ws, &ana(), "schema", &catalog, "main").await;
    let id = make_test_pipeline(&s, &ws, &schema, "orders").await;
    let dag = dag_id(&id);

    // Register DAG in fake Airflow
    af_state.dags.lock().unwrap().insert(
        dag.clone(),
        FakeDag {
            dag_id: dag.clone(),
            is_paused: false,
            next_dagrun_run_after: Some("2026-11-16T02:00:00+00:00".into()),
        },
    );

    // Register an Airflow DAG run
    let run_id = "scheduled__2026-11-15T02:00:00+00:00";
    af_state.runs.lock().unwrap().insert(
        dag.clone(),
        vec![FakeDagRun {
            dag_id: dag.clone(),
            dag_run_id: run_id.into(),
            state: "success".into(),
            run_type: "scheduled".into(),
            triggered_by: Some("timetable".into()),
            start_date: Some("2026-11-15T02:00:00+00:00".into()),
            end_date: Some("2026-11-15T02:00:15+00:00".into()),
            duration: Some(15.0),
        }],
    );

    // Register task instances
    af_state.task_instances.lock().unwrap().insert(
        (dag.clone(), run_id.into()),
        vec![
            FakeTaskInstance {
                task_id: "extract".into(),
                state: Some("success".into()),
                try_number: 1,
                start_date: Some("2026-11-15T02:00:01+00:00".into()),
                end_date: Some("2026-11-15T02:00:05+00:00".into()),
            },
            FakeTaskInstance {
                task_id: "transform".into(),
                state: Some("success".into()),
                try_number: 1,
                start_date: Some("2026-11-15T02:00:06+00:00".into()),
                end_date: Some("2026-11-15T02:00:14+00:00".into()),
            },
        ],
    );

    // Insert recorded step runs to verify loamz_run_id mapping
    let now = loamz_data_server::kernel::now_ms();
    sqlx::query(
        "INSERT INTO pipeline_step_runs (pipeline_id, run_key, run_id, created_ms) VALUES ($1, $2, $3, $4)",
    )
    .bind(&id)
    .bind(format!("{run_id}:extract:1"))
    .bind("run_extract_123")
    .bind(now)
    .execute(s.app.db.pool())
    .await
    .unwrap();

    // 1. GET /api/v1/workspaces/{ws}/pipelines
    let list_res = s
        .get(&format!("/api/v1/workspaces/{ws}/pipelines"), &ana())
        .await;
    assert_eq!(list_res.status, 200, "{}", list_res.text());
    let items = list_res.json()["items"].as_array().unwrap().clone();
    assert_eq!(items.len(), 1);
    let p = &items[0];
    assert_eq!(p["id"], id);
    assert_eq!(p["name"], "orders");
    assert_eq!(p["path"], "etl.main.orders");
    assert_eq!(p["description"], "daily orders ETL");
    assert_eq!(p["owner"], "user:ana");
    assert_eq!(p["schedule"], "0 2 * * *");
    assert_eq!(p["paused"], false);
    assert_eq!(p["steps"], 2);
    assert_eq!(p["last_run"]["id"], run_id);
    assert_eq!(p["last_run"]["state"], "success");
    assert_eq!(p["last_run"]["duration_ms"], 15000);
    assert!(!p["next_run_ms"].is_null());

    // Filter with q and state
    let filtered_q = s
        .get(
            &format!("/api/v1/workspaces/{ws}/pipelines?q=orders"),
            &ana(),
        )
        .await;
    assert_eq!(filtered_q.json()["items"].as_array().unwrap().len(), 1);
    let filtered_q_none = s
        .get(
            &format!("/api/v1/workspaces/{ws}/pipelines?q=nonexistent"),
            &ana(),
        )
        .await;
    assert_eq!(filtered_q_none.json()["items"].as_array().unwrap().len(), 0);

    let filtered_state_active = s
        .get(
            &format!("/api/v1/workspaces/{ws}/pipelines?state=active"),
            &ana(),
        )
        .await;
    assert_eq!(
        filtered_state_active.json()["items"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let filtered_state_paused = s
        .get(
            &format!("/api/v1/workspaces/{ws}/pipelines?state=paused"),
            &ana(),
        )
        .await;
    assert_eq!(
        filtered_state_paused.json()["items"]
            .as_array()
            .unwrap()
            .len(),
        0
    );

    // 2. GET /api/v1/workspaces/{ws}/pipelines/{id} definition endpoint with added schedule, paused, owner
    let def_res = s
        .get(&format!("/api/v1/workspaces/{ws}/pipelines/{id}"), &ana())
        .await;
    assert_eq!(def_res.status, 200, "{}", def_res.text());
    let def_json = def_res.json();
    assert_eq!(def_json["id"], id);
    assert_eq!(def_json["name"], "orders");
    assert_eq!(def_json["owner"], "user:ana");
    assert_eq!(def_json["schedule"], "0 2 * * *");
    assert_eq!(def_json["paused"], false);
    assert!(def_json["definition"]["steps"].is_array());

    // 3. GET /api/v1/workspaces/{ws}/pipelines/{id}/runs
    let runs_res = s
        .get(
            &format!("/api/v1/workspaces/{ws}/pipelines/{id}/runs"),
            &ana(),
        )
        .await;
    assert_eq!(runs_res.status, 200, "{}", runs_res.text());
    let run_items = runs_res.json()["items"].as_array().unwrap().clone();
    assert_eq!(run_items.len(), 1);
    let r0 = &run_items[0];
    assert_eq!(r0["id"], run_id);
    assert_eq!(r0["state"], "success");
    assert_eq!(r0["trigger"], "schedule");
    assert_eq!(r0["duration_ms"], 15000);

    let steps = r0["steps"].as_array().unwrap();
    assert_eq!(steps.len(), 2);
    let extract_step = steps.iter().find(|s| s["id"] == "extract").unwrap();
    assert_eq!(extract_step["state"], "success");
    assert_eq!(extract_step["tries"], 1);
    assert_eq!(extract_step["loamz_run_id"], "run_extract_123");

    let transform_step = steps.iter().find(|s| s["id"] == "transform").unwrap();
    assert_eq!(transform_step["state"], "success");
    assert!(transform_step["loamz_run_id"].is_null());
}
both!(pipelines_overview_list_runs_and_details);

async fn permissions_select_vs_execute_and_404(db: Db) {
    let (af_url, af_state) = start_fake_airflow().await;
    let s = server_with_airflow(db, af_url, AIRFLOW_KEY).await;

    let ws = s.acme().await;
    s.assign(&ws, &[&bob(), &zed()]).await;
    let catalog = s.make(&ws, &ana(), "catalog", "", "etl").await;
    let schema = s.make(&ws, &ana(), "schema", &catalog, "main").await;
    let id = make_test_pipeline(&s, &ws, &schema, "perm_pipe").await;
    let dag = dag_id(&id);

    af_state.dags.lock().unwrap().insert(
        dag.clone(),
        FakeDag {
            dag_id: dag.clone(),
            is_paused: false,
            next_dagrun_run_after: None,
        },
    );

    // Zed has no grants: gets 404 for list, runs, and trigger
    let zed_list = s
        .get(&format!("/api/v1/workspaces/{ws}/pipelines"), &zed())
        .await;
    assert_eq!(zed_list.json()["items"].as_array().unwrap().len(), 0);
    assert_eq!(
        s.get(
            &format!("/api/v1/workspaces/{ws}/pipelines/{id}/runs"),
            &zed()
        )
        .await
        .status,
        404
    );
    assert_eq!(
        s.post(
            &format!("/api/v1/workspaces/{ws}/pipelines/{id}/runs"),
            &zed(),
            json!({})
        )
        .await
        .status,
        404
    );

    // Give Bob SELECT on catalog, schema, and pipeline (USE_CATALOG, USE_SCHEMA, SELECT)
    let org_row: (String,) = sqlx::query_as("SELECT org_id FROM securables WHERE id = $1")
        .bind(&id)
        .fetch_one(s.app.db.pool())
        .await
        .unwrap();
    let org = org_row.0;

    for (target_sec, priv_name) in [
        (&catalog, "USE_CATALOG"),
        (&schema, "USE_SCHEMA"),
        (&id, "SELECT"),
    ] {
        sqlx::query(
            "INSERT INTO grants (org_id, principal, securable, privilege, granted_by, created_ms) VALUES ($1, 'user:bob', $2, $3, 'ana', 0)",
        )
        .bind(&org)
        .bind(target_sec)
        .bind(priv_name)
        .execute(s.app.db.pool())
        .await
        .unwrap();
    }

    // Bob can read: list shows the pipeline, GET runs works
    let bob_list = s
        .get(&format!("/api/v1/workspaces/{ws}/pipelines"), &bob())
        .await;
    assert_eq!(bob_list.status, 200);
    assert_eq!(bob_list.json()["items"].as_array().unwrap().len(), 1);

    let bob_runs = s
        .get(
            &format!("/api/v1/workspaces/{ws}/pipelines/{id}/runs"),
            &bob(),
        )
        .await;
    assert_eq!(bob_runs.status, 200);

    // Bob cannot trigger (needs EXECUTE): 403 Forbidden
    let bob_trigger = s
        .post(
            &format!("/api/v1/workspaces/{ws}/pipelines/{id}/runs"),
            &bob(),
            json!({}),
        )
        .await;
    assert_eq!(
        bob_trigger.status,
        403,
        "Bob without EXECUTE must get 403: {}",
        bob_trigger.text()
    );

    // Bob cannot pause or cancel: 403 Forbidden
    assert_eq!(
        s.put(
            &format!("/api/v1/workspaces/{ws}/pipelines/{id}/pause"),
            &bob(),
            json!({})
        )
        .await
        .status,
        403
    );
    assert_eq!(
        s.post(
            &format!("/api/v1/workspaces/{ws}/pipelines/{id}/runs/r1/cancel"),
            &bob(),
            json!({})
        )
        .await
        .status,
        403
    );

    // Now grant Bob EXECUTE on the pipeline
    sqlx::query(
        "INSERT INTO grants (org_id, principal, securable, privilege, granted_by, created_ms) VALUES ($1, 'user:bob', $2, 'EXECUTE', 'ana', 0)",
    )
    .bind(&org)
    .bind(&id)
    .execute(s.app.db.pool())
    .await
    .unwrap();

    // Now Bob CAN trigger: returns 202
    let bob_trig_ok = s
        .post(
            &format!("/api/v1/workspaces/{ws}/pipelines/{id}/runs"),
            &bob(),
            json!({}),
        )
        .await;
    assert_eq!(bob_trig_ok.status, 202, "{}", bob_trig_ok.text());
    assert!(bob_trig_ok.json()["id"].is_string());
}
both!(permissions_select_vs_execute_and_404);

async fn trigger_cancel_retry_pause_resume_and_audit(db: Db) {
    let (af_url, af_state) = start_fake_airflow().await;
    let s = server_with_airflow(db, af_url, AIRFLOW_KEY).await;

    let ws = s.acme().await;
    let catalog = s.make(&ws, &ana(), "catalog", "", "etl").await;
    let schema = s.make(&ws, &ana(), "schema", &catalog, "main").await;
    let id = make_test_pipeline(&s, &ws, &schema, "ops_pipe").await;
    let dag = dag_id(&id);

    af_state.dags.lock().unwrap().insert(
        dag.clone(),
        FakeDag {
            dag_id: dag.clone(),
            is_paused: false,
            next_dagrun_run_after: None,
        },
    );

    // 1. Trigger run -> 202
    let trig = s
        .post(
            &format!("/api/v1/workspaces/{ws}/pipelines/{id}/runs"),
            &ana(),
            json!({}),
        )
        .await;
    assert_eq!(trig.status, 202);
    let run_id = trig.json()["id"].as_str().unwrap().to_owned();

    // Setup task instance in fake Airflow for this run
    af_state.task_instances.lock().unwrap().insert(
        (dag.clone(), run_id.clone()),
        vec![FakeTaskInstance {
            task_id: "extract".into(),
            state: Some("failed".into()),
            try_number: 1,
            start_date: None,
            end_date: None,
        }],
    );

    // 2. Retry step -> 204
    let retry = s
        .post(
            &format!("/api/v1/workspaces/{ws}/pipelines/{id}/runs/{run_id}/steps/extract/retry"),
            &ana(),
            json!({}),
        )
        .await;
    assert_eq!(retry.status, 204);

    // 3. Cancel run -> 204
    let cancel = s
        .post(
            &format!("/api/v1/workspaces/{ws}/pipelines/{id}/runs/{run_id}/cancel"),
            &ana(),
            json!({}),
        )
        .await;
    assert_eq!(cancel.status, 204);

    // Verify run was marked failed
    {
        let runs_guard = af_state.runs.lock().unwrap();
        let r = runs_guard
            .get(&dag)
            .unwrap()
            .iter()
            .find(|x| x.dag_run_id == run_id)
            .unwrap();
        assert_eq!(r.state, "failed");
    }

    // 4. Pause -> 204
    let pause = s
        .put(
            &format!("/api/v1/workspaces/{ws}/pipelines/{id}/pause"),
            &ana(),
            json!({}),
        )
        .await;
    assert_eq!(pause.status, 204);
    let paused = af_state.dags.lock().unwrap().get(&dag).unwrap().is_paused;
    assert!(paused);

    // 5. Triggering while paused returns 409 Conflict
    let trig_conflict = s
        .post(
            &format!("/api/v1/workspaces/{ws}/pipelines/{id}/runs"),
            &ana(),
            json!({}),
        )
        .await;
    assert_eq!(
        trig_conflict.status,
        409,
        "Triggering when paused must return 409: {}",
        trig_conflict.text()
    );

    // 6. Resume -> 204
    let resume = s
        .put(
            &format!("/api/v1/workspaces/{ws}/pipelines/{id}/resume"),
            &ana(),
            json!({}),
        )
        .await;
    assert_eq!(resume.status, 204);
    let unpaused = !af_state.dags.lock().unwrap().get(&dag).unwrap().is_paused;
    assert!(unpaused);

    // Now trigger succeeds again -> 202
    let trig_again = s
        .post(
            &format!("/api/v1/workspaces/{ws}/pipelines/{id}/runs"),
            &ana(),
            json!({}),
        )
        .await;
    assert_eq!(trig_again.status, 202);

    // 7. Verify audit log entries
    let audit_res = s.get("/api/v1/orgs/acme/audit", &ana()).await;
    assert_eq!(audit_res.status, 200);
    let events: Vec<String> = audit_res.json()["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["action"].as_str().unwrap().to_owned())
        .collect();

    assert!(events.iter().any(|a| a == "pipeline.run"));
    assert!(events.iter().any(|a| a == "pipeline.cancel"));
    assert!(events.iter().any(|a| a == "pipeline.retry"));
    assert!(events.iter().any(|a| a == "pipeline.pause"));
    assert!(events.iter().any(|a| a == "pipeline.resume"));
}
both!(trigger_cancel_retry_pause_resume_and_audit);

async fn agent_token_pair_triggers_pipeline(db: Db) {
    let (af_url, af_state) = start_fake_airflow().await;
    let s = server_with_airflow(db, af_url, AIRFLOW_KEY).await;

    let ws = s.acme().await;
    let catalog = s.make(&ws, &ana(), "catalog", "", "etl").await;
    let schema = s.make(&ws, &ana(), "schema", &catalog, "main").await;
    let id = make_test_pipeline(&s, &ws, &schema, "agent_pipe").await;
    let dag = dag_id(&id);

    af_state.dags.lock().unwrap().insert(
        dag.clone(),
        FakeDag {
            dag_id: dag.clone(),
            is_paused: false,
            next_dagrun_run_after: None,
        },
    );

    // Assign agent-1 as a service principal in the workspace
    s.put(
        &format!("/api/v1/workspaces/{ws}/members"),
        &ana(),
        json!({"principal": "sp:agent-1", "role": "user"}),
    )
    .await;

    // Ana acting as agent-1
    let pair = ana().acting_as("agent-1");

    // Agent has not been granted on the pipeline: pair cannot trigger
    let denied = s
        .post(
            &format!("/api/v1/workspaces/{ws}/pipelines/{id}/runs"),
            &pair,
            json!({}),
        )
        .await;
    assert!(matches!(denied.status, 403 | 404), "{}", denied.text());

    // Grant agent-1 contributor on the catalog so it inherits EXECUTE on the pipeline
    s.grant(&ws, &ana(), &catalog, "sp:agent-1", "contributor")
        .await;

    // Now ana + agent-1 can trigger
    let allowed = s
        .post(
            &format!("/api/v1/workspaces/{ws}/pipelines/{id}/runs"),
            &pair,
            json!({}),
        )
        .await;
    assert_eq!(allowed.status, 202, "{}", allowed.text());
    assert!(allowed.json()["id"].is_string());
}
both!(agent_token_pair_triggers_pipeline);

/// One ignored test that uses the real Airflow if ~/.cache/loamz/airflow-venv exists.
#[tokio::test]
#[ignore = "runs against real Airflow when ~/.cache/loamz/airflow-venv exists"]
async fn real_airflow_roundtrip() {
    let venv =
        std::path::PathBuf::from(std::env::var("HOME").unwrap()).join(".cache/loamz/airflow-venv");
    if !venv.exists() {
        return;
    }
    // Real Airflow integration test placeholder
}
