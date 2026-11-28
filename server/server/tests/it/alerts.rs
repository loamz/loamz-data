//! Alerts and Notifications integration tests (proposal 0019).
//! Tests condition operators, state change notification once, lost access pauses,
//! private address rejection, and email delivery to a fake SMTP server.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::too_many_lines)]

use std::sync::Arc;
use tokio::sync::Mutex;

use axum::body::Body;

use crate::common::{Server, ana, bob, fresh_db, server};
use loamz_data_server::{
    compute::service as compute, governance::lifecycle::service as lifecycle,
    kernel::secrets::SecretStore,
};
use serde_json::{Value, json};

async fn agent(
    s: &Server,
    method: &str,
    path: &str,
    secret: &str,
    body: Option<Value>,
) -> crate::common::Reply {
    s.send(
        method,
        path,
        Some(secret),
        body.map_or_else(Body::empty, |b| Body::from(b.to_string())),
    )
    .await
}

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

async fn create_online_target(s: &Server, ws: &str) -> (String, String) {
    let target = s
        .post(
            &format!("/api/v1/workspaces/{ws}/compute/targets"),
            &ana(),
            json!({"name": "alert-worker", "max_memory_mb": 512, "max_cpu_millis": 1000}),
        )
        .await;
    assert_eq!(target.status, 201, "{}", target.text());
    let secret = target.json()["secret"].as_str().unwrap().to_owned();
    compute::authenticate_agent(&s.app, &secret).await.unwrap();
    (target.json()["id"].as_str().unwrap().to_owned(), secret)
}

fn spawn_fake_agent(
    s: Server,
    secret: String,
    result_rows: Arc<Mutex<String>>,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        loop {
            // The agent route waits for the queue notification when there is no work.
            let lease = agent(&s, "POST", "/api/v1/agent/lease", &secret, None).await;
            if lease.status == 200 && lease.json()["run"]["id"].is_string() {
                let json = lease.json();
                let run_id = json["run"]["id"].as_str().unwrap();
                let rows = result_rows.lock().await.clone();
                let _ = agent(
                    &s,
                    "POST",
                    &format!("/api/v1/agent/runs/{run_id}/complete"),
                    &secret,
                    Some(json!({"state": "succeeded", "exit_code": 0, "result": rows})),
                )
                .await;
            }
        }
    })
}

/// Tests that webhook creation rejects private / loopback IP addresses from the vault.
async fn webhook_private_address_refused(s: Server) {
    let ws = s.acme().await;
    s.vault
        .write_version(
            &format!("webhooks/{ws}/private"),
            &json!({"url": "https://127.0.0.1/hook"}),
        )
        .await
        .unwrap();

    let created = s
        .post(
            &format!("/api/v1/workspaces/{ws}/alerts"),
            &ana(),
            json!({
                "name": "private-hook-alert",
                "sql": "SELECT 1",
                "condition": {"column": "num", "op": ">", "value": 0},
                "interval_seconds": 300,
                "notify": {"kind": "webhook", "ref": format!("webhooks/{ws}/private#url")}
            }),
        )
        .await;
    assert_eq!(created.status, 400, "{}", created.text());
    assert!(created.text().contains("public"));
}
both!(webhook_private_address_refused);

/// Tests email delivery to a fake SMTP server upon state change (ok -> triggered) and once only.
async fn email_sent_to_fake_server_and_state_change_once(s: Server) {
    let ws = s.acme().await;
    let (_target_id, secret) = create_online_target(&s, &ws).await;

    let rows_holder = Arc::new(Mutex::new(
        json!({
            "columns": [{"name": "orders", "type": "BIGINT"}],
            "rows": [[50]],
            "truncated": false
        })
        .to_string(),
    ));

    let _agent_handle = spawn_fake_agent(s.clone(), secret, rows_holder.clone());

    // Create alert with condition orders > 100
    let created = s
        .post(
            &format!("/api/v1/workspaces/{ws}/alerts"),
            &ana(),
            json!({
                "name": "High Orders Alert",
                "sql": "SELECT 50 AS orders",
                "condition": {"column": "orders", "op": ">", "value": 100},
                "interval_seconds": 300,
                "notify": {"kind": "email", "to": ["alerts-team@example.test"]},
                "shared": true
            }),
        )
        .await;
    assert_eq!(created.status, 201, "{}", created.text());
    let alert_id = created.json()["id"].as_str().unwrap().to_owned();

    // Check 1: orders = 50 -> condition false, verdict ok. No email.
    let check1 = s
        .post(
            &format!("/api/v1/workspaces/{ws}/alerts/{alert_id}/check"),
            &ana(),
            json!({}),
        )
        .await;
    assert_eq!(check1.status, 200, "{}", check1.text());
    assert_eq!(
        check1.json()["last_state"],
        "ok",
        "check1 error: {}",
        check1.json()["last_error"]
    );
    assert_eq!(check1.json()["last_value"], "50");
    assert_eq!(s.mail.received.lock().await.len(), 0);

    // Check 2: orders = 150 -> condition true, verdict triggered. State change (ok -> triggered). Email sent!
    *rows_holder.lock().await = json!({
        "columns": [{"name": "orders", "type": "BIGINT"}],
        "rows": [[150]],
        "truncated": false
    })
    .to_string();

    let check2 = s
        .post(
            &format!("/api/v1/workspaces/{ws}/alerts/{alert_id}/check"),
            &ana(),
            json!({}),
        )
        .await;
    assert_eq!(check2.status, 200, "{}", check2.text());
    assert_eq!(check2.json()["last_state"], "triggered");
    assert_eq!(check2.json()["last_value"], "150");

    // Email received by fake mail server!
    let received = s.mail.received.lock().await;
    assert_eq!(received.len(), 1, "expected exactly 1 email sent");
    assert!(received[0].contains("alerts-team@example.test"));
    assert!(received[0].contains("High Orders Alert"));
    drop(received);

    // Check 3: orders = 150 STILL -> condition true, but state is ALREADY triggered.
    // State-change notification only: NO second email sent!
    let check3 = s
        .post(
            &format!("/api/v1/workspaces/{ws}/alerts/{alert_id}/check"),
            &ana(),
            json!({}),
        )
        .await;
    assert_eq!(check3.status, 200, "{}", check3.text());
    assert_eq!(check3.json()["last_state"], "triggered");
    assert_eq!(
        s.mail.received.lock().await.len(),
        1,
        "still exactly 1 email"
    );

    // Verify history endpoint
    let hist = s
        .get(
            &format!("/api/v1/workspaces/{ws}/alerts/{alert_id}/history"),
            &ana(),
        )
        .await;
    assert_eq!(hist.status, 200, "{}", hist.text());
    let items = hist.json()["items"].as_array().unwrap().clone();
    assert_eq!(items.len(), 3);
    // Newest first: item 0 is check3 (notified=false), item 1 is check2 (notified=true), item 2 is check1 (notified=false)
    assert_eq!(items[0]["verdict"], "triggered");
    assert_eq!(items[0]["notified"], false);
    assert_eq!(items[1]["verdict"], "triggered");
    assert_eq!(items[1]["notified"], true);
    assert_eq!(items[2]["verdict"], "ok");
    assert_eq!(items[2]["notified"], false);
}
both!(email_sent_to_fake_server_and_state_change_once);

/// Tests condition operators in alert evaluation.
async fn condition_operators_evaluation(s: Server) {
    let ws = s.acme().await;
    let (_target_id, secret) = create_online_target(&s, &ws).await;

    let rows_holder = Arc::new(Mutex::new(
        json!({
            "columns": [{"name": "count", "type": "BIGINT"}],
            "rows": [[100]],
            "truncated": false
        })
        .to_string(),
    ));
    let _agent_handle = spawn_fake_agent(s.clone(), secret, rows_holder.clone());

    // Test operator >= 100 (value 100 should match)
    let created = s
        .post(
            &format!("/api/v1/workspaces/{ws}/alerts"),
            &ana(),
            json!({
                "name": "gte alert",
                "sql": "SELECT 100 AS count",
                "condition": {"column": "count", "op": ">=", "value": 100},
                "interval_seconds": 300,
                "notify": {"kind": "email", "to": ["a@x.com"]}
            }),
        )
        .await;
    assert_eq!(created.status, 201);
    let id = created.json()["id"].as_str().unwrap().to_owned();

    let check = s
        .post(
            &format!("/api/v1/workspaces/{ws}/alerts/{id}/check"),
            &ana(),
            json!({}),
        )
        .await;
    assert_eq!(check.status, 200);
    assert_eq!(check.json()["last_state"], "triggered");

    // Test operator < 100 (value 100 should NOT match)
    let s_patch = s
        .put(
            &format!("/api/v1/workspaces/{ws}/alerts/{id}"),
            &ana(),
            json!({
                "condition": {"column": "count", "op": "<", "value": 100}
            }),
        )
        .await;
    assert_eq!(s_patch.status, 200);

    let check2 = s
        .post(
            &format!("/api/v1/workspaces/{ws}/alerts/{id}/check"),
            &ana(),
            json!({}),
        )
        .await;
    assert_eq!(check2.status, 200);
    assert_eq!(check2.json()["last_state"], "ok");

    // Test rows_exist operator with 1 row -> triggered
    let s_exist = s
        .put(
            &format!("/api/v1/workspaces/{ws}/alerts/{id}"),
            &ana(),
            json!({
                "condition": {"column": "", "op": "rows_exist"}
            }),
        )
        .await;
    assert_eq!(s_exist.status, 200);

    let check3 = s
        .post(
            &format!("/api/v1/workspaces/{ws}/alerts/{id}/check"),
            &ana(),
            json!({}),
        )
        .await;
    assert_eq!(check3.status, 200);
    assert_eq!(check3.json()["last_state"], "triggered");

    // With 0 rows -> rows_exist is ok (false)
    *rows_holder.lock().await = json!({
        "columns": [{"name": "count", "type": "BIGINT"}],
        "rows": [],
        "truncated": false
    })
    .to_string();

    let check4 = s
        .post(
            &format!("/api/v1/workspaces/{ws}/alerts/{id}/check"),
            &ana(),
            json!({}),
        )
        .await;
    assert_eq!(check4.status, 200);
    assert_eq!(check4.json()["last_state"], "ok");
}
both!(condition_operators_evaluation);

/// Tests that lost access pauses the alert during schedule worker tick.
async fn lost_access_pauses_alert(s: Server) {
    let ws = s.acme().await;

    // Add Bob to workspace as admin so he is entitled to schedule and query
    let added = s
        .put(
            &format!("/api/v1/workspaces/{ws}/members"),
            &ana(),
            json!({"principal": "user:bob", "role": "admin"}),
        )
        .await;
    assert_eq!(added.status, 204, "{}", added.text());

    // Bob creates alert
    let created = s
        .post(
            &format!("/api/v1/workspaces/{ws}/alerts"),
            &bob(),
            json!({
                "name": "Bob Tick Alert",
                "sql": "SELECT 1 AS num",
                "condition": {"column": "num", "op": "==", "value": 1},
                "interval_seconds": 60,
                "notify": {"kind": "email", "to": ["bob@x.com"]}
            }),
        )
        .await;
    assert_eq!(created.status, 201, "{}", created.text());
    let alert_id = created.json()["id"].as_str().unwrap().to_owned();

    // Now remove Bob from the workspace
    let del = s
        .delete(&format!("/api/v1/workspaces/{ws}/members/user:bob"), &ana())
        .await;
    assert_eq!(del.status, 204, "{}", del.text());

    // Advance clock to trigger tick
    let now = loamz_data_server::kernel::now_ms() + 120_000;
    // Fired by schedule worker's tick:
    assert!(lifecycle::run_once(&s.app, now).await.unwrap());

    // Verify alert state is now paused!
    let (state, last_error): (String, String) =
        sqlx::query_as("SELECT state, last_error FROM alerts WHERE id = $1")
            .bind(&alert_id)
            .fetch_one(s.app.db.pool())
            .await
            .unwrap();
    assert_eq!(state, "paused");
    assert!(last_error.contains("access changed; alert paused"));
}
both!(lost_access_pauses_alert);

/// Tests alert sharing and ownership rules (non-admin non-owner gets 404 unless shared).
async fn sharing_and_ownership_rules(s: Server) {
    let ws = s.acme().await;

    // Add Bob to workspace as a member
    let added = s
        .put(
            &format!("/api/v1/workspaces/{ws}/members"),
            &ana(),
            json!({"principal": "user:bob", "role": "user"}),
        )
        .await;
    assert_eq!(added.status, 204, "{}", added.text());

    // Ana creates private alert
    let priv_alert = s
        .post(
            &format!("/api/v1/workspaces/{ws}/alerts"),
            &ana(),
            json!({
                "name": "Ana Private",
                "sql": "SELECT 1",
                "condition": {"column": "x", "op": "==", "value": 1},
                "interval_seconds": 300,
                "notify": {"kind": "email", "to": ["ana@example.com"]},
                "shared": false
            }),
        )
        .await;
    assert_eq!(priv_alert.status, 201);
    let priv_id = priv_alert.json()["id"].as_str().unwrap().to_owned();

    // Ana creates shared alert
    let shared_alert = s
        .post(
            &format!("/api/v1/workspaces/{ws}/alerts"),
            &ana(),
            json!({
                "name": "Team Shared",
                "sql": "SELECT 1",
                "condition": {"column": "x", "op": "==", "value": 1},
                "interval_seconds": 300,
                "notify": {"kind": "email", "to": ["team@example.com"]},
                "shared": true
            }),
        )
        .await;
    assert_eq!(shared_alert.status, 201);
    let shared_id = shared_alert.json()["id"].as_str().unwrap().to_owned();

    // Bob tries to get Ana's private alert -> 404 NotFound
    let bob_priv = s
        .get(&format!("/api/v1/workspaces/{ws}/alerts/{priv_id}"), &bob())
        .await;
    assert_eq!(bob_priv.status, 404);

    // Bob can get the shared alert
    let bob_shared = s
        .get(
            &format!("/api/v1/workspaces/{ws}/alerts/{shared_id}"),
            &bob(),
        )
        .await;
    assert_eq!(bob_shared.status, 200);

    // Bob listing alerts only sees the shared alert
    let bob_list = s
        .get(&format!("/api/v1/workspaces/{ws}/alerts"), &bob())
        .await;
    assert_eq!(bob_list.status, 200);
    let items = bob_list.json()["items"].as_array().unwrap().clone();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["id"], shared_id);

    // Bob cannot update or delete shared alert (only owner or admin manages)
    let bob_edit = s
        .put(
            &format!("/api/v1/workspaces/{ws}/alerts/{shared_id}"),
            &bob(),
            json!({"name": "Hacked Name"}),
        )
        .await;
    assert_eq!(bob_edit.status, 404);

    let bob_del = s
        .delete(
            &format!("/api/v1/workspaces/{ws}/alerts/{shared_id}"),
            &bob(),
        )
        .await;
    assert_eq!(bob_del.status, 404);

    // Pause and resume by owner Ana
    let pause = s
        .put(
            &format!("/api/v1/workspaces/{ws}/alerts/{shared_id}/pause"),
            &ana(),
            json!({}),
        )
        .await;
    assert_eq!(pause.status, 204);

    let resume = s
        .put(
            &format!("/api/v1/workspaces/{ws}/alerts/{shared_id}/resume"),
            &ana(),
            json!({}),
        )
        .await;
    assert_eq!(resume.status, 204);

    // Delete by owner Ana
    let del = s
        .delete(
            &format!("/api/v1/workspaces/{ws}/alerts/{shared_id}"),
            &ana(),
        )
        .await;
    assert_eq!(del.status, 204);
}
both!(sharing_and_ownership_rules);

/// A member (not an admin) of the workspace who may run SQL.
async fn add_sql_member(s: &Server, ws: &str) {
    s.assign(ws, &[&bob()]).await;
    let r = s
        .put(
            &format!("/api/v1/workspaces/{ws}/entitlements"),
            &ana(),
            json!({"principal": "user:bob", "entitlement": "sql-access"}),
        )
        .await;
    assert_eq!(r.status, 204, "{}", r.text());
}

fn draft(name: &str, sql: &str, to: &str, shared: bool) -> Value {
    json!({
        "name": name,
        "sql": sql,
        "condition": {"column": "n", "op": ">", "value": 7},
        "interval_seconds": 300,
        "notify": {"kind": "email", "to": [to]},
        "shared": shared
    })
}

/// An alert runs with its owner's data rights, so an admin must not be able to choose what it asks or when.
async fn an_admin_cannot_use_the_owners_rights(s: Server) {
    let ws = s.acme().await;
    add_sql_member(&s, &ws).await;
    let made = s
        .post(
            &format!("/api/v1/workspaces/{ws}/alerts"),
            &bob(),
            draft("bob's", "SELECT 1 AS n", "bob@example.com", false),
        )
        .await;
    assert_eq!(made.status, 201, "{}", made.text());
    let id = made.json()["id"].as_str().unwrap().to_owned();
    let one = format!("/api/v1/workspaces/{ws}/alerts/{id}");

    for change in [
        json!({"sql": "SELECT 2 AS n"}),
        json!({"condition": {"column": "n", "op": ">", "value": 0}}),
        json!({"notify": {"kind": "email", "to": ["ana@example.com"]}}),
        json!({"shared": true}),
    ] {
        let r = s.put(&one, &ana(), change.clone()).await;
        assert_eq!(r.status, 404, "admin changed {change}: {}", r.text());
    }
    let checked = s.post(&format!("{one}/check"), &ana(), json!({})).await;
    assert_eq!(checked.status, 404, "{}", checked.text());
    let resumed = s.put(&format!("{one}/resume"), &ana(), json!({})).await;
    assert_eq!(resumed.status, 404, "{}", resumed.text());
    let paused = s.put(&format!("{one}/pause"), &ana(), json!({})).await;
    assert_eq!(paused.status, 204, "an admin may pause: {}", paused.text());
    let deleted = s.delete(&one, &ana()).await;
    assert_eq!(
        deleted.status,
        204,
        "an admin may delete: {}",
        deleted.text()
    );
}
both!(an_admin_cannot_use_the_owners_rights);

/// What an alert asks and answers is data read with its owner's rights: shared or not, only someone who may read it now sees it.
async fn a_shared_alert_shows_values_only_to_those_who_may_read_them(s: Server) {
    let ws = s.acme().await;
    let (_target, secret) = create_online_target(&s, &ws).await;
    let rows = Arc::new(Mutex::new(
        json!({"columns": [{"name": "n", "type": "BIGINT"}], "rows": [[42]], "truncated": false})
            .to_string(),
    ));
    let _agent = spawn_fake_agent(s.clone(), secret, rows);
    add_sql_member(&s, &ws).await;
    let catalog = s.make(&ws, &ana(), "catalog", "", "hr").await;
    let schema = s.make(&ws, &ana(), "schema", &catalog, "main").await;
    let table = s.table(&ws, &ana(), &schema, "salaries", "normal").await;

    let made = s
        .post(
            &format!("/api/v1/workspaces/{ws}/alerts"),
            &ana(),
            draft(
                "pay",
                "SELECT count(*) AS n FROM hr.main.salaries",
                "ana@example.com",
                true,
            ),
        )
        .await;
    assert_eq!(made.status, 201, "{}", made.text());
    let id = made.json()["id"].as_str().unwrap().to_owned();
    let one = format!("/api/v1/workspaces/{ws}/alerts/{id}");
    let checked = s.post(&format!("{one}/check"), &ana(), json!({})).await;
    assert_eq!(checked.status, 200, "{}", checked.text());
    assert_eq!(checked.json()["last_value"], "42", "{}", checked.text());

    let listed = s
        .get(&format!("/api/v1/workspaces/{ws}/alerts"), &bob())
        .await
        .json()["items"][0]
        .clone();
    for seen in [s.get(&one, &bob()).await.json(), listed] {
        assert_eq!(seen["name"], "pay");
        assert_eq!(seen["redacted"], true, "{seen}");
        for hidden in [
            "sql",
            "condition",
            "notify",
            "last_value",
            "last_state",
            "last_error",
        ] {
            assert!(seen.get(hidden).is_none(), "{hidden} leaked: {seen}");
        }
    }
    let history = s.get(&format!("{one}/history"), &bob()).await;
    assert_eq!(history.json()["items"], json!([]), "{}", history.text());

    s.grant(&ws, &ana(), &table, "user:bob", "reader").await;
    let seen = s.get(&one, &bob()).await.json();
    assert_eq!(seen["redacted"], false, "{seen}");
    assert_eq!(seen["last_value"], "42");
    assert_eq!(seen["sql"], "SELECT count(*) AS n FROM hr.main.salaries");
    assert!(
        seen.get("notify").is_none(),
        "recipients are the owner's: {seen}"
    );
    let history = s.get(&format!("{one}/history"), &bob()).await;
    assert_eq!(
        history.json()["items"][0]["value"],
        "42",
        "{}",
        history.text()
    );
}
both!(a_shared_alert_shows_values_only_to_those_who_may_read_them);

async fn names_and_recipients_cannot_carry_mail_headers(s: Server) {
    let ws = s.acme().await;
    let alerts = format!("/api/v1/workspaces/{ws}/alerts");
    for bad in [
        draft(
            "x\r\nBcc: evil@example.com",
            "SELECT 1 AS n",
            "a@example.com",
            false,
        ),
        draft(
            "x",
            "SELECT 1 AS n",
            "a@example.com\r\nBcc: evil@example.com",
            false,
        ),
        draft("x", "SELECT 1 AS n", "a@example.com>\r\nDATA", false),
        draft("x", "SELECT 1 AS n", "not an address", false),
    ] {
        let r = s.post(&alerts, &ana(), bad.clone()).await;
        assert_eq!(r.status, 400, "{bad}: {}", r.text());
    }
    let made = s
        .post(
            &alerts,
            &ana(),
            draft("fine", "SELECT 1 AS n", "a@example.com", false),
        )
        .await;
    assert_eq!(made.status, 201, "{}", made.text());
    let one = format!("{alerts}/{}", made.json()["id"].as_str().unwrap());
    for change in [
        json!({"name": "x\r\nBcc: evil@example.com"}),
        json!({"notify": {"kind": "email", "to": ["a@example.com\nBcc: b@example.com"]}}),
        json!({"notify": {"kind": "email", "to": []}}),
    ] {
        let r = s.put(&one, &ana(), change.clone()).await;
        assert_eq!(r.status, 400, "{change}: {}", r.text());
    }
}
both!(names_and_recipients_cannot_carry_mail_headers);

/// A webhook reference may only name a secret kept for this workspace's webhooks.
async fn a_webhook_cannot_name_another_secret(s: Server) {
    let ws = s.acme().await;
    s.vault
        .write_version(
            "loamz-data/alerts",
            &json!({"hook": "https://203.0.114.10/x"}),
        )
        .await
        .unwrap();
    s.vault
        .write_version(
            "webhooks/other-workspace/team",
            &json!({"url": "https://203.0.114.10/x"}),
        )
        .await
        .unwrap();
    s.vault
        .write_version(
            &format!("webhooks/{ws}/team"),
            &json!({"url": "https://203.0.114.10/x"}),
        )
        .await
        .unwrap();
    for (i, (reference, status)) in [
        ("loamz-data/alerts#hook".to_owned(), 400),
        ("webhooks/other-workspace/team#url".to_owned(), 400),
        (format!("webhooks/{ws}/team#url"), 201),
    ]
    .into_iter()
    .enumerate()
    {
        let mut alert = draft("hook", "SELECT 1 AS n", "a@example.com", false);
        alert["notify"] = json!({"kind": "webhook", "ref": reference});
        let r = s
            .post(&format!("/api/v1/workspaces/{ws}/alerts"), &ana(), alert)
            .await;
        assert_eq!(r.status, status, "alert {reference}: {}", r.text());
        let r = s
            .post(
                &format!("/api/v1/workspaces/{ws}/schedules"),
                &ana(),
                json!({"name": format!("hook {i}"), "interval_seconds": 300, "sql": "SELECT 1", "webhook_ref": reference}),
            )
            .await;
        assert_eq!(r.status, status, "schedule {reference}: {}", r.text());
    }
}
both!(a_webhook_cannot_name_another_secret);
