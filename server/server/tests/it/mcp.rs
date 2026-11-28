//! Streamable HTTP through the Data router and the official SDK.

#![allow(clippy::unwrap_used)]

use axum::body::Body;
use serde_json::{Value, json};

use crate::common::{ACME, Reply, Server, Who, ana, bob, fresh_db, server, token};

async fn post(
    s: &Server,
    url: &str,
    who: Option<&Who>,
    session: Option<&str>,
    body: Value,
) -> Reply {
    let bearer = who.map(token);
    let mut headers = vec![
        ("host", "localhost"),
        ("content-type", "application/json"),
        ("accept", "application/json, text/event-stream"),
    ];
    if let Some(session) = session {
        headers.extend([
            ("mcp-session-id", session),
            ("mcp-protocol-version", "2025-11-25"),
        ]);
    }
    s.send_with_headers(
        "POST",
        url,
        bearer.as_deref(),
        Body::from(body.to_string()),
        &headers,
    )
    .await
}

fn result(reply: &Reply) -> Value {
    assert_eq!(reply.status, 200, "{}", reply.text());
    if reply.content_type.starts_with("text/event-stream") {
        reply
            .text()
            .lines()
            .filter_map(|line| line.strip_prefix("data:").map(str::trim))
            .filter_map(|data| serde_json::from_str::<Value>(data).ok())
            .find(|message| message.get("id").is_some())
            .unwrap()
    } else {
        reply.json()
    }
}

fn initialize() -> Value {
    json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
        "protocolVersion": "2025-11-25",
        "capabilities": {},
        "clientInfo": {"name": "test-client", "version": "1"}
    }})
}

async fn sessions_are_bound(s: Server) {
    let ws = s.acme().await;
    let spare = s.workspace(&ana(), ACME, "Second").await;
    s.assign(&ws, &[&bob()]).await;
    let url = format!("/api/v1/workspaces/{ws}/mcp");
    assert_eq!(post(&s, &url, None, None, initialize()).await.status, 401);
    let reply = post(&s, &url, Some(&ana()), None, initialize()).await;
    assert_eq!(result(&reply)["result"]["serverInfo"]["name"], "loamz-data");
    let session = reply.header("mcp-session-id");
    assert!(!session.is_empty());
    let ready = json!({"jsonrpc":"2.0","method":"notifications/initialized"});
    assert_eq!(
        post(&s, &url, Some(&ana()), Some(&session), ready)
            .await
            .status,
        202
    );
    let ping = json!({"jsonrpc":"2.0","id":2,"method":"ping"});
    assert_eq!(
        post(&s, &url, Some(&bob()), Some(&session), ping.clone())
            .await
            .status,
        404
    );
    let other = format!("/api/v1/workspaces/{spare}/mcp");
    assert_eq!(
        post(&s, &other, Some(&ana()), Some(&session), ping.clone())
            .await
            .status,
        404
    );
    assert_eq!(
        result(&post(&s, &url, Some(&ana()), Some(&session), ping).await)["id"],
        2
    );
}

#[tokio::test]
async fn transport_sqlite() {
    sessions_are_bound(server(fresh_db(false).await).await).await;
}

#[tokio::test]
#[ignore = "needs LOAMZ_TEST_POSTGRES_URL"]
async fn transport_postgres() {
    sessions_are_bound(server(fresh_db(true).await).await).await;
}
