//! Tenant isolation, over every route the document lists: a person of another organization must get "not found" from all of them, whether they
//! name the workspace of the other organization (an outsider) or their own workspace with the other's ids (an insider). Each route that answers
//! otherwise is named below with the reason, so a new route that forgets the check fails here.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::too_many_lines)]

use crate::common;

use common::{ACME, RIVAL, Server, Who, ana, fresh_db, person, server_with_rate_limit};
use serde_json::json;

/// Routes that answer a stranger with something other than 404, and why. A path is `METHOD /path` as the document writes it.
const OPEN: &[(&str, &str)] = &[];

fn rival() -> Who {
    Who {
        orgs: vec![(RIVAL.into(), "rival".into())],
        ..person("rita")
    }
    .with_role("account-admin")
}

/// Every (method, path) of the document that a person's token reaches (the agent and tool doors have their own secrets and tickets).
fn routes() -> Vec<(String, String)> {
    let doc: serde_yaml::Value =
        serde_yaml::from_str(include_str!("../../../../specs/data/v1/openapi.yaml")).unwrap();
    let mut out = Vec::new();
    for (path, item) in doc["paths"].as_mapping().unwrap() {
        let path = path.as_str().unwrap();
        if path.starts_with("/api/v1/agent/")
            || path.contains("/superset-ui/")
            || path.contains("-ui/")
        {
            continue;
        }
        for (method, _) in item.as_mapping().unwrap() {
            let m = method.as_str().unwrap();
            if ["get", "put", "post", "delete", "patch"].contains(&m) {
                out.push((m.to_uppercase(), path.to_owned()));
            }
        }
    }
    out
}

/// A path with its parameters filled: the workspace and organization named, every other parameter one of `ids`.
fn fill(path: &str, ws: &str, org: &str, id: &str) -> String {
    let mut out = String::new();
    let mut rest = path;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let close = rest[open..].find('}').unwrap() + open;
        let name = &rest[open + 1..close];
        out.push_str(match name {
            "ws" => ws,
            "org" => org,
            "path" => "a.txt",
            _ => id,
        });
        rest = &rest[close + 1..];
    }
    out.push_str(rest);
    out
}

/// The walk sends nearly two thousand calls on one token in a moment: the rate limit is not what is being tried here, so it is set out of the way.
async fn unthrottled(postgres: bool) -> Server {
    server_with_rate_limit(fresh_db(postgres).await, 1_000_000, 1_000_000).await
}

async fn strangers_get_not_found(s: Server) {
    // acme's workspace with something of each kind in it, and a rival organization with a workspace of its own.
    let acme = s.acme().await;
    let catalog = s.make(&acme, &ana(), "catalog", "", "sales").await;
    let schema = s.make(&acme, &ana(), "schema", &catalog, "raw").await;
    let volume = s.make(&acme, &ana(), "volume", &schema, "files").await;
    let table = s.make(&acme, &ana(), "table", &schema, "orders").await;
    let function = s.make(&acme, &ana(), "function", &schema, "one").await;
    let rita = rival();
    let made = s
        .post(&format!("/api/v1/orgs/{RIVAL}/account"), &rita, json!({}))
        .await;
    assert_eq!(made.status, 201, "{}", made.text());
    let theirs = s.workspace(&rita, RIVAL, "Theirs").await;
    let ids = [
        catalog,
        schema,
        volume,
        table,
        function,
        "no-such-thing".to_owned(),
    ];

    let mut surprises: Vec<String> = Vec::new();
    let mut calls = 0;
    for (method, path) in routes() {
        let key = format!("{method} {path}");
        let own_org = path.contains("{org}");
        let in_ws = path.contains("{ws}");
        if !own_org && !in_ws {
            continue;
        }
        // The outsider names acme's workspace or organization; the insider names their own workspace with acme's ids.
        let cases: Vec<(&str, String)> = ids
            .iter()
            .flat_map(|id| {
                let mut cases = vec![("outsider", fill(&path, &acme, ACME, id))];
                if in_ws {
                    cases.push(("insider", fill(&path, &theirs, RIVAL, id)));
                }
                cases
            })
            .collect();
        for (who, url) in cases {
            if who == "insider" && !url.contains(&theirs) {
                continue;
            }
            let body = matches!(method.as_str(), "POST" | "PUT" | "PATCH").then(|| json!({}));
            let r = s.call(&method, &url, &rita, body).await;
            calls += 1;
            // An insider's own workspace answers for routes that need no id (a list of their own things): only an id taken from acme must be refused.
            let own_listing = who == "insider"
                && !path.contains("{id}")
                && !path.contains("{name}")
                && !path.contains("{run}")
                && !path.contains("{path}");
            if own_listing || r.status == 404 {
                continue;
            }
            if OPEN.iter().any(|(k, _)| *k == key) {
                continue;
            }
            surprises.push(format!("{who} {key} -> {} ({url})", r.status));
        }
    }
    surprises.sort();
    surprises.dedup();
    assert!(
        surprises.is_empty(),
        "{calls} calls; these answered a stranger with something other than not found:\n{}",
        surprises.join("\n")
    );
}

#[tokio::test]
async fn every_route_answers_a_stranger_not_found_sqlite() {
    strangers_get_not_found(unthrottled(false).await).await;
}

#[tokio::test]
#[ignore = "needs LOAMZ_TEST_POSTGRES_URL"]
async fn every_route_answers_a_stranger_not_found_postgres() {
    strangers_get_not_found(unthrottled(true).await).await;
}
