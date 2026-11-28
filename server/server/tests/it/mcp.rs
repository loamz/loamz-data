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

async fn open(s: &Server, url: &str, who: &Who) -> String {
    let reply = post(s, url, Some(who), None, initialize()).await;
    assert_eq!(result(&reply)["result"]["serverInfo"]["name"], "loamz-data");
    let session = reply.header("mcp-session-id");
    let ready = json!({"jsonrpc":"2.0","method":"notifications/initialized"});
    assert_eq!(
        post(s, url, Some(who), Some(&session), ready).await.status,
        202
    );
    session
}

async fn rpc(
    s: &Server,
    url: &str,
    who: &Who,
    session: &str,
    method: &str,
    params: Value,
) -> Value {
    result(
        &post(
            s,
            url,
            Some(who),
            Some(session),
            json!({"jsonrpc":"2.0","id":3,"method":method,"params":params}),
        )
        .await,
    )
}

async fn function(s: &Server, ws: &str, schema: &str, name: &str, sql: &str) -> String {
    let response = s.post(&format!("/api/v1/workspaces/{ws}/securables"), &ana(), json!({
        "kind":"function","parent_id":schema,"name":name,
        "definition":{"language":"sql","description":"A test function","body":sql,"reads":[],
            "parameters":[{"name":"x","type":"integer","required":true,"description":"A number"}]}
    })).await;
    assert_eq!(response.status, 201, "{}", response.text());
    response.json()["id"].as_str().unwrap().to_owned()
}

async fn online(s: &Server, ws: &str) -> String {
    let response = s
        .post(
            &format!("/api/v1/workspaces/{ws}/compute/targets"),
            &ana(),
            json!({
                "name":"mcp-worker","max_memory_mb":2048,"max_cpu_millis":1000
            }),
        )
        .await;
    let response = response.json();
    let secret = response["secret"].as_str().unwrap().to_owned();
    loamz_data_server::compute::service::authenticate_agent(&s.app, &secret)
        .await
        .unwrap();
    secret
}

async fn lease(s: &Server, secret: &str) -> Value {
    // The tool call that queues the run is in flight: the lease long-polls until there is one (204 means "not yet"), up to 20 s.
    for _ in 0..10 {
        let leased = s
            .send(
                "POST",
                "/api/v1/agent/lease?wait_s=2",
                Some(secret),
                Body::empty(),
            )
            .await;
        if leased.status == 204 {
            continue;
        }
        assert_eq!(leased.status, 200, "{}", leased.text());
        return leased.json()["run"].clone();
    }
    panic!("no run was queued for the agent within 20 s");
}

async fn complete(s: &Server, secret: &str, run: &Value, payload: Value) {
    let id = run["id"].as_str().unwrap();
    let report = json!({"state":"succeeded","exit_code":0,"result":payload.to_string()});
    let reply = s
        .send(
            "POST",
            &format!("/api/v1/agent/runs/{id}/complete"),
            Some(secret),
            Body::from(report.to_string()),
        )
        .await;
    assert_eq!(reply.status, 204, "{}", reply.text());
}

async fn functions_use_the_callers_rights(s: Server) {
    let ws = s.acme().await;
    let bob = bob();
    s.assign(&ws, &[&bob]).await;
    let root = format!("/api/v1/workspaces/{ws}");
    let url = format!("{root}/mcp");
    let cat = s.make(&ws, &ana(), "catalog", "", "tools").await;
    let schema = s.make(&ws, &ana(), "schema", &cat, "main").await;
    let allowed = function(&s, &ws, &schema, "allowed", "SELECT :x AS number").await;
    function(&s, &ws, &schema, "hidden", "SELECT :x").await;
    let secret = online(&s, &ws).await;
    let session = open(&s, &url, &bob).await;
    let tools = rpc(&s, &url, &bob, &session, "tools/list", json!({})).await;
    assert_eq!(tools["result"]["tools"][0]["name"], "list_catalog");
    assert_eq!(tools["result"]["tools"].as_array().unwrap().len(), 1);

    s.grant(&ws, &ana(), &allowed, "user:bob", "reader").await;
    let entitlement = s
        .put(
            &format!("{root}/entitlements"),
            &ana(),
            json!({"principal":"user:bob","entitlement":"sql-access"}),
        )
        .await;
    assert_eq!(entitlement.status, 204);
    let tools = rpc(&s, &url, &bob, &session, "tools/list", json!({})).await;
    let tools = tools["result"]["tools"].as_array().unwrap();
    let names: Vec<_> = tools
        .iter()
        .map(|tool| tool["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["list_catalog", "sql_query", "tools.main.allowed"]);
    assert_eq!(
        tools[2]["inputSchema"]["properties"]["x"]["type"],
        "integer"
    );
    let denied = rpc(
        &s,
        &url,
        &bob,
        &session,
        "tools/call",
        json!({"name":"tools.main.hidden","arguments":{"x":42}}),
    )
    .await;
    assert_eq!(denied["result"]["structuredContent"]["status"], 404);

    let payload = json!({"columns":["number"],"rows":[[42]]});
    let (call, ()) = tokio::join!(
        rpc(
            &s,
            &url,
            &bob,
            &session,
            "tools/call",
            json!({"name":"tools.main.allowed","arguments":{"x":42}})
        ),
        async {
            let run = lease(&s, &secret).await;
            assert!(run["spec"]["sql"].as_str().unwrap().contains("42"));
            let who: String = sqlx::query_scalar("SELECT requested_by FROM runs WHERE id = $1")
                .bind(run["id"].as_str().unwrap())
                .fetch_one(s.app.db.pool())
                .await
                .unwrap();
            assert_eq!(who, "bob");
            complete(&s, &secret, &run, payload.clone()).await;
        },
    );
    let outcome = &call["result"]["structuredContent"];
    assert_eq!(outcome["state"], "succeeded");
    assert_eq!(outcome["result"], payload);
    assert!(call["result"]["content"][0]["text"].is_string());
}

#[tokio::test]
async fn tools_sqlite() {
    functions_use_the_callers_rights(server(fresh_db(false).await).await).await;
}

#[tokio::test]
#[ignore = "needs LOAMZ_TEST_POSTGRES_URL"]
async fn tools_postgres() {
    functions_use_the_callers_rights(server(fresh_db(true).await).await).await;
}

async fn tool_calls_audit_metadata_and_bound_arguments(s: Server) {
    let ws = s.acme().await;
    let ana = ana();
    let url = format!("/api/v1/workspaces/{ws}/mcp");
    let session = open(&s, &url, &ana).await;
    let result = rpc(
        &s,
        &url,
        &ana,
        &session,
        "tools/call",
        json!({"name":"sql_query","arguments":{"sql":"private-marker".repeat(6000)}}),
    )
    .await;
    assert_eq!(result["result"]["isError"], true);
    assert_eq!(result["result"]["structuredContent"]["status"], 413);
    let result = rpc(
        &s,
        &url,
        &ana,
        &session,
        "tools/call",
        json!({"name":"private-marker","arguments":{}}),
    )
    .await;
    assert_eq!(result["result"]["structuredContent"]["status"], 404);
    let targets: Vec<String> =
        sqlx::query_scalar("SELECT target FROM audit WHERE action = 'mcp.call' ORDER BY seq")
            .fetch_all(s.app.db.pool())
            .await
            .unwrap();
    assert_eq!(targets.len(), 2);
    assert!(targets[0].contains("tool sql_query"));
    assert!(targets[1].contains("tool function"));
    assert!(
        targets
            .iter()
            .all(|target| !target.contains("private-marker"))
    );
    let runs: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM runs")
        .fetch_one(s.app.db.pool())
        .await
        .unwrap();
    assert_eq!(runs, 0);
}

#[tokio::test]
async fn audit_sqlite() {
    tool_calls_audit_metadata_and_bound_arguments(server(fresh_db(false).await).await).await;
}

#[tokio::test]
#[ignore = "needs LOAMZ_TEST_POSTGRES_URL"]
async fn audit_postgres() {
    tool_calls_audit_metadata_and_bound_arguments(server(fresh_db(true).await).await).await;
}

#[allow(clippy::too_many_lines)]
async fn builtins_and_agent_pairs_use_live_rights(s: Server) {
    let ws = s.acme().await;
    let root = format!("/api/v1/workspaces/{ws}");
    let url = format!("{root}/mcp");
    let owner = ana();
    let person = bob();
    let pair = person.clone().via_client("loamz-agents");
    s.assign(&ws, &[&person]).await;
    let member = |principal, role| json!({"principal":principal,"role":role});
    let members = format!("{root}/members");
    assert_eq!(
        s.put(&members, &owner, member("sp:loamz-agents", "user"))
            .await
            .status,
        204
    );

    let cat = s.make(&ws, &owner, "catalog", "", "tools").await;
    let schema = s.make(&ws, &owner, "schema", &cat, "main").await;
    s.make(&ws, &owner, "catalog", "", "hidden").await;
    s.make(&ws, &owner, "volume", &schema, "handbook").await;
    function(&s, &ws, &schema, "sample", "SELECT :x").await;
    let make = format!("{root}/securables");
    let kb = s.post(&make, &owner, json!({
        "kind":"knowledge_base","name":"policies","parent_id":schema,
        "definition":{"description":"", "sources":[{"kind":"volume","path":"tools.main.handbook","globs":["**/*.md"]}],
            "strategies":[{"kind":"tree"}],"refresh":{"mode":"manual"}}
    })).await;
    assert_eq!(kb.status, 201, "{}", kb.text());
    let kb = kb.json();
    let id = kb["id"].as_str().unwrap();
    let pipeline = s
        .post(
            &make,
            &owner,
            json!({
                "kind":"pipeline","name":"daily","parent_id":schema,
                "definition":{"steps":[{"id":"a","kind":"sql","sql":"SELECT 1"}]}
            }),
        )
        .await;
    assert_eq!(pipeline.status, 201, "{}", pipeline.text());
    let pipeline = pipeline.json();
    let pipeline = pipeline["id"].as_str().unwrap();
    s.grant(&ws, &owner, &cat, "user:bob", "reader").await;

    let session = open(&s, &url, &pair).await;
    let tools = rpc(&s, &url, &pair, &session, "tools/list", json!({})).await;
    assert_eq!(tools["result"]["tools"].as_array().unwrap().len(), 1);
    let headers = vec![("host", "localhost"), ("mcp-session-id", &session)];
    assert_eq!(
        s.send_with_headers(
            "DELETE",
            &url,
            Some(&token(&person)),
            Body::empty(),
            &headers
        )
        .await
        .status,
        404
    );

    s.grant(&ws, &owner, &cat, "sp:loamz-agents", "reader")
        .await;
    let tools = rpc(&s, &url, &pair, &session, "tools/list", json!({})).await;
    let tools = tools["result"]["tools"].as_array().unwrap();
    let names: Vec<_> = tools
        .iter()
        .map(|tool| tool["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        names,
        [
            "list_catalog",
            "knowledge_search",
            "run_pipeline",
            "tools.main.sample"
        ]
    );
    let catalog = rpc(
        &s,
        &url,
        &pair,
        &session,
        "tools/call",
        json!({"name":"list_catalog"}),
    )
    .await;
    assert_eq!(
        catalog["result"]["structuredContent"]["items"],
        json!([{"id":cat,"kind":"catalog","name":"tools"}])
    );
    let search = rpc(
        &s,
        &url,
        &pair,
        &session,
        "tools/call",
        json!({"name":"knowledge_search","arguments":{"id":id,"query":"policies"}}),
    )
    .await;
    assert_eq!(search["result"]["isError"], false, "{search}");
    assert_eq!(search["result"]["structuredContent"]["items"], json!([]));
    let trigger = rpc(
        &s,
        &url,
        &pair,
        &session,
        "tools/call",
        json!({"name":"run_pipeline","arguments":{"id":pipeline}}),
    )
    .await;
    assert_eq!(
        trigger["result"]["structuredContent"]["status"], 503,
        "{trigger}"
    );

    for role in ["analyst", "viewer"] {
        assert_eq!(
            s.put(&members, &owner, member("user:bob", role))
                .await
                .status,
            204
        );
        assert_eq!(
            post(
                &s,
                &url,
                Some(&pair),
                Some(&session),
                json!({"jsonrpc":"2.0","id":2,"method":"ping"})
            )
            .await
            .status,
            404
        );
    }
}

async fn sql_tool_caps_rows(s: Server) {
    let ws = s.acme().await;
    let owner = ana();
    let secret = online(&s, &ws).await;
    let url = format!("/api/v1/workspaces/{ws}/mcp");
    let session = open(&s, &url, &owner).await;
    let headers = [
        ("host", "localhost"),
        ("origin", "https://untrusted.example"),
        ("mcp-session-id", &session),
        ("accept", "application/json, text/event-stream"),
        ("content-type", "application/json"),
    ];
    let origin = s
        .send_with_headers(
            "POST",
            &url,
            Some(&token(&owner)),
            Body::from(initialize().to_string()),
            &headers,
        )
        .await;
    assert_eq!(origin.status, 403);
    let (call, ()) = tokio::join!(
        rpc(
            &s,
            &url,
            &owner,
            &session,
            "tools/call",
            json!({"name":"sql_query","arguments":{"sql":"SELECT 1 AS n","limit":500}})
        ),
        async {
            let run = lease(&s, &secret).await;
            assert_eq!(run["spec"]["limit"], 200);
            complete(
                &s,
                &secret,
                &run,
                json!({"columns":["n"],"rows":vec![json!([1]); 201]}),
            )
            .await;
        }
    );
    let rows = call["result"]["structuredContent"]["result"]["rows"]
        .as_array()
        .unwrap();
    assert_eq!(rows.len(), 200);
    let closed = s
        .send_with_headers(
            "DELETE",
            &url,
            Some(&token(&owner)),
            Body::empty(),
            &[("host", "localhost"), ("mcp-session-id", &session)],
        )
        .await;
    assert_eq!(closed.status, 202, "{}", closed.text());
    let ping = json!({"jsonrpc":"2.0","id":2,"method":"ping"});
    assert_eq!(
        post(&s, &url, Some(&owner), Some(&session), ping)
            .await
            .status,
        404
    );
}

#[tokio::test]
async fn client_sqlite() {
    let (a, b) = tokio::join!(fresh_db(false), fresh_db(false));
    let (a, b) = tokio::join!(server(a), server(b));
    tokio::join!(
        builtins_and_agent_pairs_use_live_rights(a),
        sql_tool_caps_rows(b)
    );
}

#[tokio::test]
#[ignore = "needs LOAMZ_TEST_POSTGRES_URL"]
async fn client_postgres() {
    let (a, b) = tokio::join!(fresh_db(true), fresh_db(true));
    let (a, b) = tokio::join!(server(a), server(b));
    tokio::join!(
        builtins_and_agent_pairs_use_live_rights(a),
        sql_tool_caps_rows(b)
    );
}
