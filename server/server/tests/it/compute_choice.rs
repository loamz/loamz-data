//! SQL Lab's compute picker: a person's BI queries run on the compute they chose, independent of the catalog they browse.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::common::{Server, ana, fresh_db, server, token};
use loamz_data_server::{
    compute::service as compute,
    governance::{context::identity_of, workspaces::ui_session},
};
use serde_json::json;

async fn target(s: &Server, ws: &str, name: &str) -> String {
    let made = s
        .post(
            &format!("/api/v1/workspaces/{ws}/compute/targets"),
            &ana(),
            json!({"name": name, "max_memory_mb": 512, "max_cpu_millis": 1000}),
        )
        .await;
    assert_eq!(made.status, 201, "{}", made.text());
    compute::authenticate_agent(&s.app, made.json()["secret"].as_str().unwrap())
        .await
        .unwrap();
    made.json()["id"].as_str().unwrap().to_owned()
}

async fn ran_on(s: &Server, ws: &str, bearer: &str) -> String {
    let r = s
        .send(
            "POST",
            &format!("/api/v1/workspaces/{ws}/sql/statements"),
            Some(bearer),
            axum::body::Body::from(json!({"sql": "SELECT 1", "wait_s": 0}).to_string()),
        )
        .await;
    assert_eq!(r.status, 202, "{}", r.text());
    r.json()["target_id"].as_str().unwrap().to_owned()
}

async fn bi_queries_run_on_the_chosen_compute(s: Server) {
    let ws = s.acme().await;
    let first = target(&s, &ws, "first").await;
    let second = target(&s, &ws, "second").await;
    let ana_identity = identity_of(&s.app, &token(&ana())).await.unwrap();
    let bi = ui_session::tool_token(&s.app, &ana_identity, &ws)
        .await
        .unwrap();

    let (listed, chosen) = compute::compute_choice(&s.app, &ana_identity, &ws)
        .await
        .unwrap();
    assert_eq!((listed.len(), chosen), (2, None));

    compute::choose_compute(&s.app, &ana_identity, &ws, Some(&second))
        .await
        .unwrap();
    assert_eq!(
        ran_on(&s, &ws, &bi).await,
        second,
        "a BI query runs on the chosen compute"
    );
    assert_eq!(
        compute::compute_choice(&s.app, &ana_identity, &ws)
            .await
            .unwrap()
            .1
            .as_deref(),
        Some(second.as_str())
    );
    compute::choose_compute(&s.app, &ana_identity, &ws, Some(&first))
        .await
        .unwrap();
    assert_eq!(
        ran_on(&s, &ws, &bi).await,
        first,
        "and follows a new choice"
    );

    // Another workspace's compute, or one that does not exist, cannot be chosen.
    assert!(
        compute::choose_compute(&s.app, &ana_identity, &ws, Some("nope"))
            .await
            .is_err()
    );
    // Choosing none leaves it to the workspace again.
    compute::choose_compute(&s.app, &ana_identity, &ws, None)
        .await
        .unwrap();
    assert_eq!(
        compute::compute_choice(&s.app, &ana_identity, &ws)
            .await
            .unwrap()
            .1,
        None
    );
}

#[tokio::test]
async fn sqlite() {
    bi_queries_run_on_the_chosen_compute(server(fresh_db(false).await).await).await;
}

#[tokio::test]
#[ignore = "needs LOAMZ_TEST_POSTGRES_URL"]
async fn postgres() {
    bi_queries_run_on_the_chosen_compute(server(fresh_db(true).await).await).await;
}
