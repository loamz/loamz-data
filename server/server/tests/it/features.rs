//! Feature views on both databases, with a real `PostgreSQL` as the online store: the catalog object and who sees it, the jobs queued for
//! materialization and point-in-time joins (checked again at the lease), lineage, and reading online values.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::too_many_lines)]

use axum::body::Body;
use loamz_data_server::compute::service as compute;
use serde_json::{Value, json};
use sqlx::{Connection, PgConnection};

use crate::common::{Server, ana, bob, fresh_db, server};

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

fn dev_url() -> String {
    std::env::var("LOAMZ_TEST_POSTGRES_URL")
        .unwrap_or_else(|_| "postgres://data:data-dev-only@127.0.0.1:55434/data".into())
}

/// The host and port of the dev `PostgreSQL`: the server connects to the customer's database there, so they must match the test's own.
fn dev_address() -> (String, u16) {
    let options: sqlx::postgres::PgConnectOptions = dev_url().parse().unwrap();
    (options.get_host().to_owned(), options.get_port())
}

/// A database of its own on the dev `PostgreSQL`, standing for the customer's: the online store lives in it.
struct Customer {
    name: String,
}

impl Customer {
    async fn new() -> Self {
        let name = format!("feat_{}", uuid::Uuid::new_v4().simple());
        let mut admin = PgConnection::connect(&dev_url()).await.unwrap();
        sqlx::query(sqlx::AssertSqlSafe(format!("CREATE DATABASE {name}")))
            .execute(&mut admin)
            .await
            .unwrap();
        Self { name }
    }

    async fn connect(&self) -> PgConnection {
        let url = dev_url();
        let (base, _) = url.rsplit_once('/').unwrap();
        PgConnection::connect(&format!("{base}/{}", self.name))
            .await
            .unwrap()
    }
}

impl Drop for Customer {
    fn drop(&mut self) {
        let (url, name) = (dev_url(), self.name.clone());
        let _ = std::thread::spawn(move || {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap()
                .block_on(async {
                    if let Ok(mut admin) = PgConnection::connect(&url).await {
                        let _ = sqlx::query(sqlx::AssertSqlSafe(format!(
                            "DROP DATABASE IF EXISTS {name} WITH (FORCE)"
                        )))
                        .execute(&mut admin)
                        .await;
                    }
                });
        })
        .join();
    }
}

struct Lab {
    ws: String,
    schema: String,
    events: String,
    secret: String,
    customer: Customer,
}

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

fn definition() -> Value {
    json!({
        "entities": [{"name": "user", "key": "user_id", "type": "int64"}],
        "source": "ml.fs.events", "timestamp": "event_ts",
        "features": [{"name": "clicks", "type": "int64", "description": "clicks"}, {"name": "score", "type": "float64"}],
        "ttl_hours": 24, "online": true, "connection": "features_pg"
    })
}

async fn lab(s: &Server) -> Lab {
    let ws = s.acme().await;
    s.assign(&ws, &[&bob()]).await;
    let catalog = s.make(&ws, &ana(), "catalog", "", "ml").await;
    let schema = s.make(&ws, &ana(), "schema", &catalog, "fs").await;
    let made = s
        .post(
            &format!("/api/v1/workspaces/{ws}/tables"),
            &ana(),
            json!({"parent_id": schema, "name": "events", "columns": [
                {"name": "user_id", "type": "long"}, {"name": "event_ts", "type": "timestamptz"},
                {"name": "clicks", "type": "long"}, {"name": "score", "type": "double"}, {"name": "label", "type": "string"}]}),
        )
        .await;
    assert_eq!(made.status, 201, "{}", made.text());
    let events = made.json()["id"].as_str().unwrap().to_owned();
    let customer = Customer::new().await;
    let (host, port) = dev_address();
    let r = s
        .post(
            &format!("/api/v1/workspaces/{ws}/connections"),
            &ana(),
            json!({"name": "features_pg", "kind": "postgres", "host": host, "port": port, "database": customer.name,
                   "username": "data", "password": "data-dev-only", "tls_mode": "disable", "allowed_hosts": [host]}),
        )
        .await;
    assert_eq!(r.status, 201, "{}", r.text());
    let target = s
        .post(
            &format!("/api/v1/workspaces/{ws}/compute/targets"),
            &ana(),
            json!({"name": "worker", "max_memory_mb": 4096, "max_cpu_millis": 1000}),
        )
        .await;
    let secret = target.json()["secret"].as_str().unwrap().to_owned();
    compute::authenticate_agent(&s.app, &secret).await.unwrap();
    let _ = agent(s, "POST", "/api/v1/agent/lease?wait_s=0", &secret, None).await;
    Lab {
        ws,
        schema,
        events,
        secret,
        customer,
    }
}

async fn make_view(
    s: &Server,
    l: &Lab,
    who: &crate::common::Who,
    name: &str,
    def: Value,
) -> crate::common::Reply {
    s.post(
        &format!("/api/v1/workspaces/{}/securables", l.ws),
        who,
        json!({"kind": "feature_view", "parent_id": l.schema, "name": name, "definition": def}),
    )
    .await
}

async fn view(s: &Server, l: &Lab) -> String {
    let r = make_view(s, l, &ana(), "user_stats", definition()).await;
    assert_eq!(r.status, 201, "{}", r.text());
    r.json()["id"].as_str().unwrap().to_owned()
}

async fn feature_view_is_a_checked_catalog_object_that_hides_from_strangers(s: Server) {
    let l = lab(&s).await;

    // A definition is checked against the real source: its columns, their types, the timestamp, the connection.
    for (why, change) in [
        (
            "a column the source does not have",
            json!({"features": [{"name": "nope", "type": "int64"}]}),
        ),
        (
            "a type that does not fit the column",
            json!({"features": [{"name": "clicks", "type": "string"}]}),
        ),
        (
            "a timestamp that is not one",
            json!({"timestamp": "clicks"}),
        ),
        (
            "a key of the wrong type",
            json!({"entities": [{"name": "user", "key": "label", "type": "int64"}]}),
        ),
        (
            "a source that is not there",
            json!({"source": "ml.fs.missing"}),
        ),
        (
            "a connection that is not there",
            json!({"connection": "nowhere"}),
        ),
        ("online without a connection", json!({"connection": null})),
        ("a script", json!({"script": "import os"})),
    ] {
        let mut def = definition();
        for (k, v) in change.as_object().unwrap() {
            def[k] = v.clone();
        }
        let r = make_view(&s, &l, &ana(), "bad", def).await;
        assert!(
            matches!(r.status, 400 | 404),
            "{why}: {} {}",
            r.status,
            r.text()
        );
    }
    // Someone with no right on the schema cannot make one, and cannot tell the source exists.
    assert_eq!(
        make_view(&s, &l, &bob(), "mine", definition()).await.status,
        404
    );

    let id = view(&s, &l).await;
    let one = format!("/api/v1/workspaces/{}/features/{id}", l.ws);
    let all = format!("/api/v1/workspaces/{}/features", l.ws);
    let got = s.get(&one, &ana()).await;
    assert_eq!(got.status, 200, "{}", got.text());
    assert_eq!(got.json()["definition"]["connection"], "features_pg");
    assert_eq!(got.json()["store"]["state"], "ready");
    assert_eq!(got.json()["store"]["entities"], 0);

    // bob sees nothing: not the view, not the list entry, not its history; nothing says it exists.
    assert_eq!(s.get(&one, &bob()).await.status, 404);
    assert_eq!(s.get(&format!("{one}/runs"), &bob()).await.status, 404);
    assert_eq!(s.get(&all, &bob()).await.json()["items"], json!([]));
    assert_eq!(
        s.post(&format!("{one}/materialize"), &bob(), json!({}))
            .await
            .status,
        404
    );
    let body = json!({"views": ["ml.fs.user_stats"], "entities": [{"user_id": 1}]});
    assert_eq!(
        s.post(
            &format!("/api/v1/workspaces/{}/features/online", l.ws),
            &bob(),
            body.clone()
        )
        .await
        .status,
        404
    );

    // A reader sees it, without the connection's name; reading is all they may do.
    s.grant(&l.ws, &ana(), &l.schema, "user:bob", "reader")
        .await;
    let seen = s.get(&one, &bob()).await;
    assert_eq!(seen.status, 200, "{}", seen.text());
    assert!(seen.json()["definition"]["connection"].is_null());
    assert_eq!(
        s.get(&all, &bob()).await.json()["items"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(s.put(&one, &bob(), definition()).await.status, 404);
    assert_eq!(
        s.post(&format!("{one}/materialize"), &bob(), json!({}))
            .await
            .status,
        404
    );

    // The owner changes it; changing it to something that does not fit is refused.
    let mut changed = definition();
    changed["ttl_hours"] = json!(48);
    assert_eq!(s.put(&one, &ana(), changed).await.status, 204);
    assert_eq!(
        s.get(&one, &ana()).await.json()["definition"]["ttl_hours"],
        48
    );
    let mut broken = definition();
    broken["features"] = json!([{"name": "label", "type": "int64"}]);
    assert_eq!(s.put(&one, &ana(), broken).await.status, 400);

    // Dropping it is a durable task and leaves nothing.
    let gone = s
        .delete(
            &format!("/api/v1/workspaces/{}/securables/{id}", l.ws),
            &ana(),
        )
        .await;
    assert_eq!(gone.status, 202, "{}", gone.text());
    s.work().await;
    assert_eq!(s.get(&one, &ana()).await.status, 404);
}
both!(feature_view_is_a_checked_catalog_object_that_hides_from_strangers);

async fn online_values_need_select_and_stop_at_the_ttl(s: Server) {
    let l = lab(&s).await;
    let id = view(&s, &l).await;
    let online = format!("/api/v1/workspaces/{}/features/online", l.ws);
    let ask = |entities: Value| json!({"views": ["ml.fs.user_stats"], "entities": entities});

    // Materializing makes the store's table; the job (here: the rows it would write) fills it.
    let queued = s
        .post(
            &format!("/api/v1/workspaces/{}/features/{id}/materialize", l.ws),
            &ana(),
            json!({}),
        )
        .await;
    assert_eq!(queued.status, 202, "{}", queued.text());
    let run = queued.json()["id"].as_str().unwrap().to_owned();
    let lease = agent(&s, "POST", "/api/v1/agent/lease?wait_s=2", &l.secret, None).await;
    assert_eq!(lease.status, 200, "{}", lease.text());
    let leased = lease.json();
    assert_eq!(leased["egress"][0]["name"], "features_pg");
    assert_eq!(
        leased["run"]["spec"]["features"],
        json!({"op": "materialize", "views": [id]})
    );
    assert_eq!(leased["run"]["spec"]["inputs"][0]["id"], l.events);
    assert_eq!(leased["run"]["spec"]["table_writes"], json!([]));
    let script = leased["run"]["spec"]["script"].as_str().unwrap();
    assert!(
        !script.contains("data-dev-only"),
        "the password is never in the job"
    );

    let now = loamz_data_server::kernel::now_ms();
    let mut db = l.customer.connect().await;
    for (key, vals, at) in [
        ("[1]", json!({"clicks": 7, "score": 0.5}), now - 3_600_000),
        (
            "[2]",
            json!({"clicks": 9, "score": 1.5}),
            now - 48 * 3_600_000,
        ),
    ] {
        sqlx::query("INSERT INTO loamz_features.online (view_id, entity_key, vals, event_ms, written_ms) VALUES ($1, $2, $3, $4, $4)")
            .bind(&id)
            .bind(key)
            .bind(vals.to_string())
            .bind(at)
            .execute(&mut db)
            .await
            .unwrap();
    }
    let done = agent(
        &s,
        "POST",
        &format!("/api/v1/agent/runs/{run}/complete"),
        &l.secret,
        Some(json!({"state": "succeeded", "exit_code": 0, "stdout": "{\"rows\": 2, \"view\": \"user_stats\"}", "stderr": "", "result": "", "error": ""})),
    )
    .await;
    assert_eq!(done.status, 204, "{}", done.text());

    let r = s
        .post(
            &online,
            &ana(),
            ask(json!([{"user_id": 1}, {"user_id": 2}, {"user_id": 3}])),
        )
        .await;
    assert_eq!(r.status, 200, "{}", r.text());
    let rows = r.json()["rows"].clone();
    assert_eq!(
        rows[0],
        json!({"user_id": 1, "ml.fs.user_stats.clicks": 7, "ml.fs.user_stats.score": 0.5})
    );
    // Older than the ttl, and never stored: nothing, not a stale value.
    assert_eq!(
        rows[1],
        json!({"user_id": 2, "ml.fs.user_stats.clicks": null, "ml.fs.user_stats.score": null})
    );
    assert_eq!(rows[2]["ml.fs.user_stats.clicks"], Value::Null);

    // Wrong keys and wrong types are the caller's mistake.
    for bad in [
        json!([{"user_id": "1"}]),
        json!([{"user_id": 1, "other": 2}]),
        json!([{}]),
        json!([]),
    ] {
        assert_eq!(s.post(&online, &ana(), ask(bad)).await.status, 400);
    }

    // The history knows the run, and lineage runs from the source table to the view.
    let history = s
        .get(
            &format!("/api/v1/workspaces/{}/features/{id}/runs", l.ws),
            &ana(),
        )
        .await;
    assert_eq!(history.status, 200, "{}", history.text());
    assert_eq!(history.json()["items"][0]["op"], "materialize");
    assert_eq!(history.json()["items"][0]["rows"], 2);
    assert_eq!(history.json()["items"][0]["state"], "succeeded");
    let lineage = s
        .get(
            &format!(
                "/api/v1/workspaces/{}/securables/{id}/lineage?direction=up",
                l.ws
            ),
            &ana(),
        )
        .await;
    assert_eq!(lineage.status, 200, "{}", lineage.text());
    assert!(
        lineage.json()["edges"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["src"] == l.events.as_str() && e["dst"] == id.as_str()),
        "{}",
        lineage.text()
    );

    // bob is a reader of the schema: he reads values but cannot change or materialize; without SELECT he reads nothing.
    assert_eq!(
        s.post(&online, &bob(), ask(json!([{"user_id": 1}])))
            .await
            .status,
        404
    );
    s.grant(&l.ws, &ana(), &l.schema, "user:bob", "reader")
        .await;
    assert_eq!(
        s.post(&online, &bob(), ask(json!([{"user_id": 1}])))
            .await
            .status,
        200
    );

    // A view that is not online has no store to read.
    let mut plain = definition();
    plain["online"] = json!(false);
    plain["connection"] = Value::Null;
    assert_eq!(
        make_view(&s, &l, &ana(), "offline_only", plain)
            .await
            .status,
        201
    );
    let r = s
        .post(
            &online,
            &ana(),
            json!({"views": ["ml.fs.offline_only"], "entities": [{"user_id": 1}]}),
        )
        .await;
    assert_eq!(r.status, 503, "{}", r.text());

    // Dropping the view takes its values out of the customer's database.
    let gone = s
        .delete(
            &format!("/api/v1/workspaces/{}/securables/{id}", l.ws),
            &ana(),
        )
        .await;
    assert_eq!(gone.status, 202, "{}", gone.text());
    s.work().await;
    let left: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM loamz_features.online WHERE view_id = $1")
            .bind(&id)
            .fetch_one(&mut db)
            .await
            .unwrap();
    assert_eq!(left, 0);
}
both!(online_values_need_select_and_stop_at_the_ttl);

async fn a_feature_job_is_checked_again_at_the_lease(s: Server) {
    let l = lab(&s).await;
    let id = view(&s, &l).await;
    // bob may change the view and use the connection, and may read the source: he can materialize.
    s.grant(&l.ws, &ana(), &l.schema, "user:bob", "contributor")
        .await;
    let put = |principal: &str, grant: bool| {
        let (s, ws) = (&s, l.ws.clone());
        let principal = principal.to_owned();
        async move {
            s.put(
                &format!("/api/v1/workspaces/{ws}/connections/features_pg/grants"),
                &ana(),
                json!({"principal": principal, "grant": grant}),
            )
            .await
        }
    };
    assert_eq!(
        s.put(
            &format!("/api/v1/workspaces/{}/entitlements", l.ws),
            &ana(),
            json!({"principal": "user:bob", "entitlement": "compute-create"})
        )
        .await
        .status,
        204
    );
    // Without USE_CONNECTION he is told there is no such view or connection.
    let url = format!("/api/v1/workspaces/{}/features/{id}/materialize", l.ws);
    assert_eq!(s.post(&url, &bob(), json!({})).await.status, 404);
    assert_eq!(put("user:bob", true).await.status, 204);
    let queued = s.post(&url, &bob(), json!({})).await;
    assert_eq!(queued.status, 202, "{}", queued.text());
    let run = queued.json()["id"].as_str().unwrap().to_owned();
    // His right to the view goes before a machine takes the job: the job does not run.
    let revoke = s
        .delete(
            &format!(
                "/api/v1/workspaces/{}/securables/{}/grants/user:bob",
                l.ws, l.schema
            ),
            &ana(),
        )
        .await;
    assert_eq!(revoke.status, 204, "{}", revoke.text());
    let lease = agent(&s, "POST", "/api/v1/agent/lease?wait_s=0", &l.secret, None).await;
    assert_eq!(lease.status, 204, "{}", lease.text());
    let after = s
        .get(&format!("/api/v1/workspaces/{}/runs/{run}", l.ws), &ana())
        .await;
    assert_eq!(after.json()["state"], "failed", "{}", after.text());
}
both!(a_feature_job_is_checked_again_at_the_lease);

async fn a_point_in_time_join_is_a_job_that_makes_one_table(s: Server) {
    let l = lab(&s).await;
    let id = view(&s, &l).await;
    let training = s
        .post(
            &format!("/api/v1/workspaces/{}/tables", l.ws),
            &ana(),
            json!({"parent_id": l.schema, "name": "labels", "columns": [
                {"name": "user_id", "type": "long"}, {"name": "event_timestamp", "type": "timestamptz"}, {"name": "bought", "type": "boolean"}]}),
        )
        .await;
    assert_eq!(training.status, 201, "{}", training.text());
    let url = format!("/api/v1/workspaces/{}/features/historical", l.ws);
    let request = |views: Value, output: &str| json!({"entity_table": "ml.fs.labels", "views": views, "output": output});

    for (why, body) in [
        ("no views", request(json!([]), "ml.fs.train")),
        (
            "a view that is not there",
            request(json!(["ml.fs.missing"]), "ml.fs.train"),
        ),
        (
            "an output that is not a table name",
            request(json!(["ml.fs.user_stats"]), "train"),
        ),
        (
            "an entity table without the key",
            json!({"entity_table": "ml.fs.events", "timestamp": "label", "views": ["ml.fs.user_stats"], "output": "ml.fs.train"}),
        ),
    ] {
        let r = s.post(&url, &ana(), body).await;
        assert!(
            matches!(r.status, 400 | 404),
            "{why}: {} {}",
            r.status,
            r.text()
        );
    }
    // bob can see none of it.
    assert_eq!(
        s.post(
            &url,
            &bob(),
            request(json!(["ml.fs.user_stats"]), "ml.fs.train")
        )
        .await
        .status,
        404
    );

    let queued = s
        .post(
            &url,
            &ana(),
            request(json!(["ml.fs.user_stats"]), "ml.fs.train"),
        )
        .await;
    assert_eq!(queued.status, 202, "{}", queued.text());
    let run = queued.json()["id"].as_str().unwrap().to_owned();
    let lease = agent(&s, "POST", "/api/v1/agent/lease?wait_s=2", &l.secret, None).await;
    assert_eq!(lease.status, 200, "{}", lease.text());
    let spec = lease.json()["run"]["spec"].clone();
    assert_eq!(spec["features"], json!({"op": "historical", "views": [id]}));
    assert_eq!(spec["table_writes"][0]["name"], "ml.fs.train");
    assert_eq!(
        spec["inputs"].as_array().unwrap().len(),
        2,
        "the entity table and the one source"
    );
    let train = s.table(&l.ws, &ana(), &l.schema, "train", "").await;
    let done = agent(
        &s,
        "POST",
        &format!("/api/v1/agent/runs/{run}/complete"),
        &l.secret,
        Some(json!({"state": "succeeded", "exit_code": 0, "stdout": "{\"rows\": 3}", "stderr": "", "result": "", "error": ""})),
    )
    .await;
    assert_eq!(done.status, 204, "{}", done.text());
    // The result now exists, so asking for it again is a conflict, not an overwrite.
    assert_eq!(
        s.post(
            &url,
            &ana(),
            request(json!(["ml.fs.user_stats"]), "ml.fs.train")
        )
        .await
        .status,
        409
    );
    // View to table lineage.
    let lineage = s
        .get(
            &format!(
                "/api/v1/workspaces/{}/securables/{train}/lineage?direction=up",
                l.ws
            ),
            &ana(),
        )
        .await;
    assert!(
        lineage.json()["edges"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["src"] == id.as_str() && e["dst"] == train.as_str()),
        "{}",
        lineage.text()
    );
}
both!(a_point_in_time_join_is_a_job_that_makes_one_table);

async fn erasing_a_person_takes_their_views_values_out_of_the_online_store(s: Server) {
    let l = lab(&s).await;
    // bob makes a view of his own over the source he may read, with a connection he may use.
    s.grant(&l.ws, &ana(), &l.schema, "user:bob", "contributor")
        .await;
    let granted = s
        .put(
            &format!("/api/v1/workspaces/{}/connections/features_pg/grants", l.ws),
            &ana(),
            json!({"principal": "user:bob", "grant": true}),
        )
        .await;
    assert_eq!(granted.status, 204, "{}", granted.text());
    let made = make_view(&s, &l, &bob(), "bobs", definition()).await;
    assert_eq!(made.status, 201, "{}", made.text());
    let id = made.json()["id"].as_str().unwrap().to_owned();
    let mut db = l.customer.connect().await;
    for statement in [
        "CREATE SCHEMA loamz_features",
        "CREATE TABLE loamz_features.online (view_id TEXT NOT NULL, entity_key TEXT NOT NULL, vals TEXT NOT NULL, event_ms BIGINT NOT NULL, written_ms BIGINT NOT NULL, PRIMARY KEY (view_id, entity_key))",
    ] {
        sqlx::query(statement).execute(&mut db).await.unwrap();
    }
    sqlx::query("INSERT INTO loamz_features.online VALUES ($1, '[1]', '{}', 1, 1)")
        .bind(&id)
        .execute(&mut db)
        .await
        .unwrap();
    let erase = s
        .post(
            &format!("/api/v1/orgs/{}/erase", crate::common::ACME),
            &ana(),
            json!({"subject": "user:bob"}),
        )
        .await;
    assert_eq!(erase.status, 202, "{}", erase.text());
    s.work().await;
    let left: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM loamz_features.online")
        .fetch_one(&mut db)
        .await
        .unwrap();
    assert_eq!(left, 0);
    let one = format!("/api/v1/workspaces/{}/features/{id}", l.ws);
    assert_eq!(s.get(&one, &ana()).await.status, 404);
}
both!(erasing_a_person_takes_their_views_values_out_of_the_online_store);
