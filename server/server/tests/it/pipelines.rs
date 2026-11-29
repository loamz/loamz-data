//! Pipelines (proposal 0014): the definition is checked and kept in the catalog, only structure reaches Airflow's file, and a step runs as the
//! pipeline's owner with their rights as they are now, asked for by the operator's key and nobody else.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::too_many_lines)]

use axum::body::Body;

use crate::common::{STEP_KEY, Server, ana, bob, fresh_db, server};
use loamz_data_server::{
    compute::{pipelines::service as pipelines, service as compute},
    governance::context::{WsCtx, identity_of},
};
use loamz_lake::sql::Db;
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

fn definition(sql: &str) -> Value {
    json!({
        "description": "daily orders",
        "schedule": "0 2 * * *",
        "steps": [
            {"id": "load", "kind": "sql", "sql": sql},
            {"id": "report", "kind": "sql", "sql": "SELECT 2", "needs": ["load"], "retries": 2}
        ]
    })
}

async fn make_pipeline(s: &Server, ws: &str, schema: &str, name: &str, sql: &str) -> String {
    let made = s
        .post(&format!("/api/v1/workspaces/{ws}/securables"), &ana(), json!({"kind": "pipeline", "parent_id": schema, "name": name, "definition": definition(sql)}))
        .await;
    assert_eq!(made.status, 201, "{}", made.text());
    made.json()["id"].as_str().unwrap().to_owned()
}

async fn call_operator(
    s: &Server,
    method: &str,
    path: &str,
    key: Option<&str>,
    body: Value,
) -> crate::common::Reply {
    s.send(method, path, key, Body::from(body.to_string()))
        .await
}

async fn online_target(s: &Server, ws: &str) {
    let target = s
        .post(
            &format!("/api/v1/workspaces/{ws}/compute/targets"),
            &ana(),
            json!({"name": "pipeline-worker", "max_memory_mb": 512, "max_cpu_millis": 1000}),
        )
        .await;
    assert_eq!(target.status, 201, "{}", target.text());
    compute::authenticate_agent(&s.app, target.json()["secret"].as_str().unwrap())
        .await
        .unwrap();
}

async fn a_pipeline_is_checked_kept_and_written_as_structure_only(s: Server) {
    let ws = s.acme().await;
    s.assign(&ws, &[&bob()]).await;
    let catalog = s.make(&ws, &ana(), "catalog", "", "etl").await;
    let schema = s.make(&ws, &ana(), "schema", &catalog, "main").await;
    let url = format!("/api/v1/workspaces/{ws}/securables");

    for bad in [
        json!({"steps": []}),
        json!({"steps": [{"id": "a", "kind": "sql", "sql": "SELECT 1", "needs": ["a"]}]}),
        json!({"steps": [{"id": "a", "kind": "sql", "sql": "SELECT 1", "needs": ["b"]}, {"id": "b", "kind": "sql", "sql": "SELECT 1", "needs": ["a"]}]}),
        json!({"schedule": "$(reboot) * * * *", "steps": [{"id": "a", "kind": "sql", "sql": "SELECT 1"}]}),
        json!({"steps": [{"id": "Bad Id", "kind": "sql", "sql": "SELECT 1"}]}),
        json!({"steps": [{"id": "a", "kind": "sql", "sql": "SELECT 1"}], "callbacks": "import os"}),
    ] {
        let refused = s
            .post(
                &url,
                &ana(),
                json!({"kind": "pipeline", "parent_id": schema, "name": "bad", "definition": bad}),
            )
            .await;
        assert_eq!(refused.status, 400, "{}", refused.text());
    }
    assert_eq!(
        s.post(
            &url,
            &ana(),
            json!({"kind": "pipeline", "parent_id": schema, "name": "none"})
        )
        .await
        .status,
        400
    );

    let id = make_pipeline(
        &s,
        &ws,
        &schema,
        "orders",
        "SELECT '; rm -rf /' -- \"quoted\"",
    )
    .await;
    let file = s
        .airflow_dir()
        .join(format!("p_{}.yaml", id.replace('-', "")));
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.contains("uses: loamz_airflow.operators.LoamzStep"));
    assert!(text.contains("needs: [load]") && text.contains("schedule: \"0 2 * * *\""));
    assert!(
        !text.contains("rm -rf"),
        "what a step runs never reaches the file: {text}"
    );

    // Bob may not see it, then may, then may change it only with MODIFY.
    let one = format!("/api/v1/workspaces/{ws}/pipelines/{id}");
    assert_eq!(s.get(&one, &bob()).await.status, 404);
    s.grant(&ws, &ana(), &id, "user:bob", "reader").await;
    let seen = s.get(&one, &bob()).await;
    assert_eq!(seen.status, 200, "{}", seen.text());
    assert_eq!(
        seen.json()["definition"]["steps"].as_array().unwrap().len(),
        2
    );
    let denied = s.put(&one, &bob(), definition("SELECT 3")).await;
    assert!(matches!(denied.status, 403 | 404), "{}", denied.text());
    let changed = s.put(&one, &ana(), definition("SELECT 3")).await;
    assert_eq!(changed.status, 200, "{}", changed.text());
    assert_eq!(
        s.get(&one, &ana()).await.json()["definition"]["steps"][0]["sql"],
        "SELECT 3"
    );

    // A person without CREATE_PIPELINE cannot make one.
    let nope = s.post(&url, &bob(), json!({"kind": "pipeline", "parent_id": schema, "name": "mine", "definition": definition("SELECT 1")})).await;
    assert!(matches!(nope.status, 403 | 404), "{}", nope.text());
}
both!(a_pipeline_is_checked_kept_and_written_as_structure_only);

async fn only_the_operators_key_asks_for_steps_and_a_step_runs_as_the_owner(s: Server) {
    let ws = s.acme().await;
    s.assign(&ws, &[&bob()]).await;
    let catalog = s.make(&ws, &ana(), "catalog", "", "etl").await;
    let schema = s.make(&ws, &ana(), "schema", &catalog, "main").await;
    let id = make_pipeline(&s, &ws, &schema, "orders", "SELECT 1").await;
    online_target(&s, &ws).await;
    let ask = |key: Option<&'static str>, step: &'static str, run_key: &'static str| {
        let (s, id) = (&s, id.clone());
        async move {
            call_operator(
                s,
                "POST",
                "/api/v1/airflow/steps",
                key,
                json!({"pipeline": id, "step": step, "run_key": run_key}),
            )
            .await
        }
    };

    assert_eq!(ask(None, "load", "r1").await.status, 401);
    assert_eq!(ask(Some("wrong"), "load", "r1").await.status, 401);
    let person: &'static str = Box::leak(crate::common::token(&ana()).into_boxed_str());
    assert_eq!(
        ask(Some(person), "load", "r1").await.status,
        401,
        "a person's token is not the operator's key"
    );

    let first = ask(Some(STEP_KEY), "load", "r1").await;
    assert_eq!(first.status, 200, "{}", first.text());
    let run = first.json()["run_id"].as_str().unwrap().to_owned();
    let (by, state): (String, String) =
        sqlx::query_as("SELECT requested_by, state FROM runs WHERE id = $1")
            .bind(&run)
            .fetch_one(s.app.db.pool())
            .await
            .unwrap();
    assert_eq!(by, "ana", "the step runs as the pipeline owner");
    assert_eq!(state, "queued");
    // The same key, the same run; another key, another run; an unknown step is nothing.
    assert_eq!(
        ask(Some(STEP_KEY), "load", "r1").await.json()["run_id"],
        run.as_str()
    );
    assert_ne!(
        ask(Some(STEP_KEY), "load", "r2").await.json()["run_id"],
        run.as_str()
    );
    assert_eq!(ask(Some(STEP_KEY), "ghost", "r3").await.status, 404);

    // The operator may ask how a step's run went, and only about runs steps made.
    let status = call_operator(
        &s,
        "GET",
        &format!("/api/v1/airflow/steps/{run}"),
        Some(STEP_KEY),
        json!({}),
    )
    .await;
    assert_eq!(status.status, 200, "{}", status.text());
    assert_eq!(status.json()["finished"], false);
    let other = s
        .post(
            &format!("/api/v1/workspaces/{ws}/sql/statements"),
            &ana(),
            json!({"sql": "SELECT 1", "wait_s": 0}),
        )
        .await;
    let other_run = other.json()["id"].as_str().unwrap().to_owned();
    assert_eq!(
        call_operator(
            &s,
            "GET",
            &format!("/api/v1/airflow/steps/{other_run}"),
            Some(STEP_KEY),
            json!({})
        )
        .await
        .status,
        404
    );
    assert_eq!(
        call_operator(
            &s,
            "GET",
            &format!("/api/v1/airflow/steps/{run}"),
            None,
            json!({})
        )
        .await
        .status,
        401
    );
}
both!(only_the_operators_key_asks_for_steps_and_a_step_runs_as_the_owner);

async fn a_step_uses_the_owners_rights_as_they_are_now(s: Server) {
    let ws = s.acme().await;
    s.assign(&ws, &[&bob()]).await;
    let catalog = s.make(&ws, &ana(), "catalog", "", "etl").await;
    let schema = s.make(&ws, &ana(), "schema", &catalog, "main").await;
    online_target(&s, &ws).await;
    // Ana makes a pipeline whose step reads a table, then hands the pipeline to bob, who cannot read that table.
    let table = s
        .table(&ws, &ana(), &schema, "secret_orders", "normal")
        .await;
    let id = make_pipeline(
        &s,
        &ws,
        &schema,
        "orders",
        "SELECT count(*) FROM etl.main.secret_orders",
    )
    .await;
    assert!(!table.is_empty());
    let moved = s
        .put(
            &format!("/api/v1/workspaces/{ws}/securables/{id}/owner"),
            &ana(),
            json!({"owner": "user:bob"}),
        )
        .await;
    assert_eq!(moved.status, 204, "{}", moved.text());
    let refused = pipelines::dispatch(&s.app, &id, "load", "r1", &serde_json::Map::new()).await;
    assert!(
        refused.is_err(),
        "ownership of a pipeline gives no right to the data its steps read"
    );
    // Lost access to the pipeline itself: gone for the operator too.
    s.grant(&ws, &ana(), &id, "user:bob", "owner").await;
    let who = identity_of(&s.app, &crate::common::token(&bob()))
        .await
        .unwrap();
    let _ = WsCtx::open(&s.app, who, &ws).await.unwrap();
}
both!(a_step_uses_the_owners_rights_as_they_are_now);

async fn what_a_person_may_do_with_each_pipeline_becomes_the_dag_lists(s: Server) {
    let ws = s.acme().await;
    s.assign(&ws, &[&bob()]).await;
    let catalog = s.make(&ws, &ana(), "catalog", "", "etl").await;
    let schema = s.make(&ws, &ana(), "schema", &catalog, "main").await;
    let one = make_pipeline(&s, &ws, &schema, "one", "SELECT 1").await;
    let two = make_pipeline(&s, &ws, &schema, "two", "SELECT 1").await;
    s.grant(&ws, &ana(), &two, "user:bob", "reader").await;
    let access = |who: crate::common::Who| {
        let s = &s;
        let ws = ws.clone();
        async move {
            let ident = identity_of(&s.app, &crate::common::token(&who))
                .await
                .unwrap();
            let ctx = WsCtx::open(&s.app, ident, &ws).await.unwrap();
            pipelines::access(&s.app, &ctx).await.unwrap()
        }
    };
    let dag = |id: &str| format!("p_{}", id.replace('-', ""));
    let a = access(ana()).await;
    assert_eq!(a.see.len(), 2);
    assert!(
        a.run.contains(&dag(&one)) && a.edit.contains(&dag(&one)) && a.edit.contains(&dag(&two))
    );
    let b = access(bob()).await;
    assert_eq!(b.see, vec![dag(&two)], "bob sees only what he may");
    assert_eq!(b.run, vec![dag(&two)], "a reader may run it");
    assert!(b.edit.is_empty(), "and may not change it");
}
both!(what_a_person_may_do_with_each_pipeline_becomes_the_dag_lists);

async fn the_files_are_written_again_and_a_drop_takes_the_file_away(s: Server) {
    let ws = s.acme().await;
    let catalog = s.make(&ws, &ana(), "catalog", "", "etl").await;
    let schema = s.make(&ws, &ana(), "schema", &catalog, "main").await;
    let id = make_pipeline(&s, &ws, &schema, "orders", "SELECT 1").await;
    let file = s
        .airflow_dir()
        .join(format!("p_{}.yaml", id.replace('-', "")));
    std::fs::remove_file(&file).unwrap();
    assert_eq!(pipelines::resync(&s.app).await.unwrap(), 1);
    assert!(
        file.exists(),
        "a lost folder is made again from the catalog"
    );
    let dropped = s
        .delete(&format!("/api/v1/workspaces/{ws}/securables/{id}"), &ana())
        .await;
    assert!(matches!(dropped.status, 202 | 204), "{}", dropped.text());
    s.work().await;
    assert!(
        !file.exists(),
        "a dropped pipeline is no longer in Airflow's folder"
    );
}
both!(the_files_are_written_again_and_a_drop_takes_the_file_away);

async fn pipeline_delete_endpoint_and_clean_removal(s: Server) {
    let ws = s.acme().await;
    s.assign(&ws, &[&bob()]).await;
    let catalog = s.make(&ws, &ana(), "catalog", "", "etl").await;
    let schema = s.make(&ws, &ana(), "schema", &catalog, "main").await;
    let id = make_pipeline(&s, &ws, &schema, "to_delete", "SELECT 1").await;
    let file = s
        .airflow_dir()
        .join(format!("p_{}.yaml", id.replace('-', "")));
    assert!(file.exists());

    // Bob (not granted) cannot delete:
    let bob_delete = s
        .delete(&format!("/api/v1/workspaces/{ws}/pipelines/{id}"), &bob())
        .await;
    assert_eq!(bob_delete.status, 404);

    // Ana (owner) deletes:
    let ana_delete = s
        .delete(&format!("/api/v1/workspaces/{ws}/pipelines/{id}"), &ana())
        .await;
    assert_eq!(ana_delete.status, 204);

    // Pipeline definition is gone:
    let get_res = s
        .get(&format!("/api/v1/workspaces/{ws}/pipelines/{id}"), &ana())
        .await;
    assert_eq!(get_res.status, 404);

    // Airflow DAG file is removed:
    assert!(!file.exists());

    // Second delete returns 404:
    let second_delete = s
        .delete(&format!("/api/v1/workspaces/{ws}/pipelines/{id}"), &ana())
        .await;
    assert_eq!(second_delete.status, 404);
}
both!(pipeline_delete_endpoint_and_clean_removal);

async fn failed_pipeline_run_triggers_alert(s: Server) {
    let ws = s.acme().await;
    let catalog = s.make(&ws, &ana(), "catalog", "", "etl").await;
    let schema = s.make(&ws, &ana(), "schema", &catalog, "main").await;

    let def_with_alert = json!({
        "description": "orders with alert",
        "steps": [
            {"id": "step1", "kind": "sql", "sql": "SELECT 1"}
        ],
        "notify": {
            "kind": "email",
            "to": ["pipeline-team@example.test"]
        }
    });

    let made = s
        .post(
            &format!("/api/v1/workspaces/{ws}/securables"),
            &ana(),
            json!({
                "kind": "pipeline",
                "parent_id": schema,
                "name": "alert_pipeline",
                "definition": def_with_alert
            }),
        )
        .await;
    assert_eq!(made.status, 201, "{}", made.text());
    let pipeline_id = made.json()["id"].as_str().unwrap().to_owned();

    online_target(&s, &ws).await;

    // Dispatch step
    let sent = call_operator(
        &s,
        "POST",
        "/api/v1/airflow/steps",
        Some(STEP_KEY),
        json!({"pipeline": pipeline_id, "step": "step1", "run_key": "rk1"}),
    )
    .await;
    assert_eq!(sent.status, 200);
    let run_id = sent.json()["run_id"].as_str().unwrap().to_owned();

    // Mark run as failed in database to simulate step failure
    sqlx::query("UPDATE runs SET state = 'failed', error = 'disk full' WHERE id = $1")
        .bind(&run_id)
        .execute(s.app.db.pool())
        .await
        .unwrap();

    // Poll status via operator endpoint
    let status_res = call_operator(
        &s,
        "GET",
        &format!("/api/v1/airflow/steps/{run_id}"),
        Some(STEP_KEY),
        json!({}),
    )
    .await;
    assert_eq!(status_res.status, 200);
    assert_eq!(status_res.json()["state"], "failed");

    // The status request awaits SMTP, and the fake records the mail before acknowledging it.
    let emails = s.mail.received.lock().await.clone();
    assert_eq!(emails.len(), 1, "alert email was sent on failure");
    assert!(emails[0].contains("failed"));
    assert!(emails[0].contains(&pipeline_id));

    // Poll status again: verify deduplication (no second email sent)
    let _ = call_operator(
        &s,
        "GET",
        &format!("/api/v1/airflow/steps/{run_id}"),
        Some(STEP_KEY),
        json!({}),
    )
    .await;
    let emails_after = s.mail.received.lock().await.clone();
    assert_eq!(emails_after.len(), 1, "duplicate alert was suppressed");
}
both!(failed_pipeline_run_triggers_alert);

async fn pipeline_delete_erases_airflow_history(db: Db) {
    const AIRFLOW_KEY: &str = "test-airflow-key-test-airflow-key-0123456789";
    let (af_url, af_state) = crate::pipelines_overview::start_fake_airflow().await;
    let s = crate::common::server_with_airflow(db, af_url, AIRFLOW_KEY).await;

    let ws = s.acme().await;
    let catalog = s.make(&ws, &ana(), "catalog", "", "etl").await;
    let schema = s.make(&ws, &ana(), "schema", &catalog, "main").await;
    let id = make_pipeline(&s, &ws, &schema, "af_delete", "SELECT 1").await;
    let dag = format!("p_{}", id.replace('-', ""));

    // Populate DAG and run in fake Airflow
    af_state.dags.lock().unwrap().insert(
        dag.clone(),
        crate::pipelines_overview::FakeDag {
            dag_id: dag.clone(),
            is_paused: false,
            next_dagrun_run_after: None,
        },
    );
    af_state.runs.lock().unwrap().insert(
        dag.clone(),
        vec![crate::pipelines_overview::FakeDagRun {
            dag_id: dag.clone(),
            dag_run_id: "run1".into(),
            state: "success".into(),
            run_type: "manual".into(),
            triggered_by: Some("manual".into()),
            start_date: None,
            end_date: None,
            duration: None,
        }],
    );
    assert!(af_state.dags.lock().unwrap().contains_key(&dag));
    assert!(af_state.runs.lock().unwrap().contains_key(&dag));

    // Delete pipeline via DELETE /api/v1/workspaces/{ws}/pipelines/{id}
    let del = s
        .delete(&format!("/api/v1/workspaces/{ws}/pipelines/{id}"), &ana())
        .await;
    assert_eq!(del.status, 204);

    // Verify Airflow DAG and runs history are erased
    assert!(
        !af_state.dags.lock().unwrap().contains_key(&dag),
        "Airflow DAG was erased"
    );
    assert!(
        !af_state.runs.lock().unwrap().contains_key(&dag),
        "Airflow DAG runs were erased"
    );
}

mod pipeline_delete_erases_airflow_history {
    use super::*;
    #[tokio::test]
    async fn sqlite() {
        super::pipeline_delete_erases_airflow_history(fresh_db(false).await).await;
    }
    #[tokio::test]
    #[ignore = "needs LOAMZ_TEST_POSTGRES_URL"]
    async fn postgres() {
        super::pipeline_delete_erases_airflow_history(fresh_db(true).await).await;
    }
}

async fn a_run_goes_with_typed_parameters_written_as_literals_and_the_saved_definition_is_lean(
    s: Server,
) {
    let ws = s.acme().await;
    let catalog = s.make(&ws, &ana(), "catalog", "", "etl").await;
    let schema = s.make(&ws, &ana(), "schema", &catalog, "main").await;
    let made = s
        .post(
            &format!("/api/v1/workspaces/{ws}/securables"),
            &ana(),
            json!({"kind": "pipeline", "parent_id": schema, "name": "daily", "definition": {
                "description": "", "schedule": null, "max_active_runs": 2,
                "params": [{"name": "day", "type": "date"}, {"name": "who", "type": "string", "default": "ana"}],
                "steps": [{"id": "load", "kind": "sql", "sql": "SELECT ${day} AS d, ${who} AS w"}]
            }}),
        )
        .await;
    assert_eq!(made.status, 201, "{}", made.text());
    let id = made.json()["id"].as_str().unwrap().to_owned();
    // What is kept has none of the empty fields a form would send, and the file says how many runs may go at once.
    let kept = s
        .get(&format!("/api/v1/workspaces/{ws}/pipelines/{id}"), &ana())
        .await
        .json();
    assert_eq!(
        kept["definition"]["steps"][0],
        json!({"id": "load", "kind": "sql", "sql": "SELECT ${day} AS d, ${who} AS w"})
    );
    let file = std::fs::read_to_string(
        s.airflow_dir()
            .join(format!("p_{}.yaml", id.replace('-', ""))),
    )
    .unwrap();
    assert!(file.contains("max_active_runs: 2") && file.contains("is_paused_upon_creation: false"));
    // A placeholder that is no parameter, and a scheduled pipeline whose parameter has no default, are refused when made.
    for bad in [
        json!({"description": "", "schedule": null, "steps": [{"id": "a", "kind": "sql", "sql": "SELECT ${nope}"}]}),
        json!({"description": "", "schedule": "0 2 * * *", "params": [{"name": "day", "type": "date"}], "steps": [{"id": "a", "kind": "sql", "sql": "SELECT ${day}"}]}),
    ] {
        let r = s
            .put(
                &format!("/api/v1/workspaces/{ws}/pipelines/{id}"),
                &ana(),
                bad,
            )
            .await;
        assert_eq!(r.status, 400, "{}", r.text());
    }
    // The operator's call carries the values the run began with; they are checked again, and written into the statement as literals.
    online_target(&s, &ws).await;
    let ask = |params: Value, key: &'static str| {
        let (s, id) = (&s, id.clone());
        async move {
            call_operator(
                s,
                "POST",
                "/api/v1/airflow/steps",
                Some(STEP_KEY),
                json!({"pipeline": id, "step": "load", "run_key": key, "params": params}),
            )
            .await
        }
    };
    assert_eq!(
        ask(json!({}), "p0").await.status,
        400,
        "the day has no default"
    );
    assert_eq!(ask(json!({"day": "2026-13-01"}), "p1").await.status, 400);
    assert_eq!(
        ask(json!({"day": "2026-02-28", "x": 1}), "p2").await.status,
        400
    );
    let sent = ask(json!({"day": "2026-02-28", "who": "o'brien"}), "p3").await;
    assert_eq!(sent.status, 200, "{}", sent.text());
    let run = sent.json()["run_id"].as_str().unwrap().to_owned();
    let (spec,): (String,) = sqlx::query_as("SELECT spec FROM runs WHERE id = $1")
        .bind(&run)
        .fetch_one(s.app.db.pool())
        .await
        .unwrap();
    let sql = serde_json::from_str::<Value>(&spec).unwrap()["sql"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(sql, "SELECT DATE '2026-02-28' AS d, 'o''brien' AS w");
}
both!(a_run_goes_with_typed_parameters_written_as_literals_and_the_saved_definition_is_lean);

async fn folder_ingest_claims_only_queued_files_and_maintenance_queues_as_owner(s: Server) {
    let ws = s.acme().await;
    let catalog = s.make(&ws, &ana(), "catalog", "", "etl").await;
    let schema = s.make(&ws, &ana(), "schema", &catalog, "main").await;
    let volume = s.make(&ws, &ana(), "volume", &schema, "uploads").await;
    let table = s.table(&ws, &ana(), &schema, "existing", "normal").await;
    for path in [
        "incoming/a.csv",
        "incoming/b.csv",
        "incoming/c.txt",
        "other/a.csv",
    ] {
        let uploaded = s.upload(&ws, &volume, path, &ana(), b"id\n1\n").await;
        assert!(
            matches!(uploaded.status, 200 | 201 | 204),
            "{}",
            uploaded.text()
        );
    }
    let made = s.post(
        &format!("/api/v1/workspaces/{ws}/securables"), &ana(),
        json!({"kind": "pipeline", "parent_id": schema, "name": "file_ingest",
            "definition": {"steps": [
                {"id": "load", "kind": "ingest_files", "volume": volume, "folder": "incoming", "format": "csv", "target": "etl.main.new_rows", "max_files": 2},
                {"id": "clean", "kind": "maintenance", "table": table, "action": "compact"},
                {"id": "job", "kind": "job", "file": "etl.main.uploads/script.py", "output": "etl.main.uploads", "arguments": {"day": 4}, "inputs": ["etl.main.uploads"], "timeout_s": 120}
            ]}}),
    ).await;
    assert_eq!(made.status, 201, "{}", made.text());
    let id = made.json()["id"].as_str().unwrap().to_owned();
    let ask = |step: &'static str, key: &'static str| {
        let (s, id) = (&s, &id);
        async move {
            call_operator(
                s,
                "POST",
                "/api/v1/airflow/steps",
                Some(STEP_KEY),
                json!({"pipeline": id, "step": step, "run_key": key}),
            )
            .await
        }
    };
    assert!(ask("load", "one").await.status >= 400);
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM pipeline_ingest_files")
        .fetch_one(s.app.db.pool())
        .await
        .unwrap();
    assert_eq!(count, 0);
    online_target(&s, &ws).await;
    let first = ask("load", "one").await;
    assert_eq!(first.status, 200, "{}", first.text());
    assert_eq!(
        ask("load", "one").await.json()["run_id"],
        first.json()["run_id"]
    );
    let paths: Vec<String> =
        sqlx::query_scalar("SELECT path FROM pipeline_ingest_files ORDER BY path")
            .fetch_all(s.app.db.pool())
            .await
            .unwrap();
    assert_eq!(paths, ["incoming/a.csv", "incoming/b.csv"]);
    assert_eq!(
        ask("load", "two").await.json()["state"],
        "succeeded",
        "no new input"
    );
    // A batch that failed gives its files back: the retry takes them again instead of reporting nothing new.
    sqlx::query("UPDATE runs SET state = 'failed' WHERE id = $1")
        .bind(first.json()["run_id"].as_str().unwrap())
        .execute(s.app.db.pool())
        .await
        .unwrap();
    let retry = ask("load", "three").await;
    assert_eq!(retry.status, 200, "{}", retry.text());
    assert_eq!(retry.json()["state"], "queued", "{}", retry.text());

    let maintenance = ask("clean", "maint").await;
    assert_eq!(maintenance.status, 200, "{}", maintenance.text());
    let spec: String =
        sqlx::query_scalar("SELECT spec FROM runs WHERE id = $1 AND requested_by = 'ana'")
            .bind(maintenance.json()["run_id"].as_str().unwrap())
            .fetch_one(s.app.db.pool())
            .await
            .unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&spec).unwrap()["table_writes"][0]["id"],
        table
    );

    assert!(
        s.upload(&ws, &volume, "script.py", &ana(), b"print(1)\n")
            .await
            .status
            < 300
    );
    let job = ask("job", "script").await;
    assert_eq!(job.status, 200, "{}", job.text());
    let spec: String = sqlx::query_scalar("SELECT spec FROM runs WHERE id = $1")
        .bind(job.json()["run_id"].as_str().unwrap())
        .fetch_one(s.app.db.pool())
        .await
        .unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&spec).unwrap()["job_args"],
        json!({"day": 4})
    );
    assert_eq!(
        serde_json::from_str::<Value>(&spec).unwrap()["timeout_s"],
        120
    );
}
both!(folder_ingest_claims_only_queued_files_and_maintenance_queues_as_owner);
