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

pub(crate) struct FakeMailServer {
    pub(crate) port: u16,
    pub(crate) received: Arc<Mutex<Vec<String>>>,
    pub(crate) shutdown: tokio::sync::broadcast::Sender<()>,
}

impl FakeMailServer {
    pub(crate) async fn start() -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let received = Arc::new(Mutex::new(Vec::new()));
        let (tx, mut rx) = tokio::sync::broadcast::channel::<()>(1);
        let rec = received.clone();

        tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = rx.recv() => break,
                    accept_res = listener.accept() => {
                        let Ok((mut socket, _)) = accept_res else { break; };
                        let rec_inner = rec.clone();
                        tokio::spawn(async move {
                            use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
                            let (reader, mut writer) = socket.split();
                            let mut reader = BufReader::new(reader);
                            let mut line = String::new();

                            let _ = writer.write_all(b"220 mail.example.test ESMTP\r\n").await;
                            loop {
                                line.clear();
                                if reader.read_line(&mut line).await.unwrap_or(0) == 0 {
                                    break;
                                }
                                if line.starts_with("EHLO") || line.starts_with("HELO") {
                                    let _ = writer.write_all(b"250-mail.example.test\r\n250 HELP\r\n").await;
                                } else if line.starts_with("MAIL FROM") {
                                    let _ = writer.write_all(b"250 2.1.0 Ok\r\n").await;
                                } else if line.starts_with("RCPT TO") {
                                    let _ = writer.write_all(b"250 2.1.5 Ok\r\n").await;
                                } else if line.starts_with("DATA") {
                                    let _ = writer.write_all(b"354 End data with <CR><LF>.<CR><LF>\r\n").await;
                                    let mut email_data = String::new();
                                    loop {
                                        line.clear();
                                        if reader.read_line(&mut line).await.unwrap_or(0) == 0 {
                                            break;
                                        }
                                        if line == ".\r\n" || line == ".\n" {
                                            break;
                                        }
                                        email_data.push_str(&line);
                                    }
                                    rec_inner.lock().await.push(email_data);
                                    let _ = writer.write_all(b"250 2.0.0 Ok: queued\r\n").await;
                                } else if line.starts_with("QUIT") {
                                    let _ = writer.write_all(b"221 2.0.0 Bye\r\n").await;
                                    break;
                                }
                            }
                        });
                    }
                }
            }
        });

        Self {
            port,
            received,
            shutdown: tx,
        }
    }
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
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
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

    let created = s
        .post(
            &format!("/api/v1/workspaces/{ws}/alerts"),
            &ana(),
            json!({
                "name": "private-hook-alert",
                "sql": "SELECT 1",
                "condition": {"column": "num", "op": ">", "value": 0},
                "interval_seconds": 300,
                "notify": {"kind": "webhook", "ref": "loamz-data/alerts#private"}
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

    let mail_server = FakeMailServer::start().await;
    s.vault
        .write_version(
            "loamz-data/smtp",
            &json!({"url": format!("smtp://127.0.0.1:{}", mail_server.port)}),
        )
        .await
        .unwrap();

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
    assert_eq!(mail_server.received.lock().await.len(), 0);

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
    let received = mail_server.received.lock().await;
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
        mail_server.received.lock().await.len(),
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

    let _ = mail_server.shutdown.send(());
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
