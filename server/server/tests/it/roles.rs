//! A role is a bundle of places: a viewer sees dashboards only, an analyst adds the catalog and SQL, and what is outside the bundle does not
//! exist for the caller (404, never 403).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::too_many_lines)]

use super::common::{Server, Who, ana, bob, cy, fresh_db, server};
use serde_json::json;

async fn status(s: &Server, base: &str, who: &Who, path: &str) -> u16 {
    s.get(&format!("{base}{path}"), who).await.status
}

async fn places_follow_the_role(postgres: bool) {
    let s = server(fresh_db(postgres).await).await;
    let ws = s.acme().await;
    let base = format!("/api/v1/workspaces/{ws}");
    for (who, role) in [(bob(), "viewer"), (cy(), "analyst")] {
        let r = s
            .put(
                &format!("{base}/members"),
                &ana(),
                json!({"principal": who.id(), "role": role}),
            )
            .await;
        assert_eq!(r.status, 204, "{}", r.text());
    }
    // The workspace itself says what the caller is.
    let w = s.get(&base, &bob()).await;
    assert_eq!((w.status, w.json()["role"].clone()), (200, json!("viewer")));
    let w = s.get(&base, &cy()).await;
    assert_eq!(
        (w.status, w.json()["role"].clone()),
        (200, json!("analyst"))
    );

    // A viewer: dashboards only. Everything else is a place that is not there.
    for path in [
        "/securables",
        "/schedules",
        "/runs",
        "/queries",
        "/gateway/usage",
        "/gateway/endpoints",
        "/members",
    ] {
        assert_eq!(
            status(&s, &base, &bob(), path).await,
            404,
            "a viewer must not reach {path}"
        );
    }
    let sql = s
        .post(
            &format!("{base}/sql/statements"),
            &bob(),
            json!({"sql": "select 1"}),
        )
        .await;
    assert_eq!(sql.status, 404, "a viewer asks no SQL: {}", sql.text());
    let door = s
        .post(&format!("{base}/superset-ui/session"), &bob(), json!({}))
        .await;
    assert_ne!(door.status, 404, "a viewer may open dashboards");

    // An analyst: the catalog and SQL, not the engineering places.
    for path in ["/securables", "/runs", "/queries", "/functions"] {
        assert_eq!(
            status(&s, &base, &cy(), path).await,
            200,
            "an analyst reaches {path}"
        );
    }
    for path in [
        "/schedules",
        "/gateway/usage",
        "/gateway/endpoints",
        "/members",
    ] {
        assert_eq!(
            status(&s, &base, &cy(), path).await,
            404,
            "an analyst must not reach {path}"
        );
    }
    let made = s
        .post(
            &format!("{base}/securables"),
            &cy(),
            json!({"kind": "catalog", "parent_id": "", "name": "mine"}),
        )
        .await;
    assert_eq!(
        made.status,
        404,
        "an analyst does not make objects: {}",
        made.text()
    );

    // A change of role holds at once.
    let r = s
        .put(
            &format!("{base}/members"),
            &ana(),
            json!({"principal": bob().id(), "role": "user"}),
        )
        .await;
    assert_eq!(r.status, 204);
    assert_eq!(status(&s, &base, &bob(), "/schedules").await, 200);
    let r = s
        .put(
            &format!("{base}/members"),
            &ana(),
            json!({"principal": bob().id(), "role": "chief"}),
        )
        .await;
    assert_eq!(r.status, 400, "an unknown role is refused");
}

#[tokio::test]
async fn sqlite() {
    places_follow_the_role(false).await;
}

#[tokio::test]
#[ignore = "needs LOAMZ_TEST_POSTGRES_URL"]
async fn postgres() {
    places_follow_the_role(true).await;
}
