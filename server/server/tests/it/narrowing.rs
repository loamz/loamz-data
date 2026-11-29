//! A request that narrows itself with `X-Loamz-Catalogs` reaches only those catalogs, whoever sends it: the owner of everything included.
//! This is what an agents server sends for the catalogs an agent's creator chose.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use axum::body::Body;
use serde_json::{Value, json};

use crate::common::{Server, ana, fresh_db, server, token};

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

async fn limited(
    s: &Server,
    method: &str,
    path: &str,
    only: &str,
    body: Value,
) -> crate::common::Reply {
    s.send_with_headers(
        method,
        path,
        Some(&token(&ana())),
        Body::from(if body.is_null() {
            String::new()
        } else {
            body.to_string()
        }),
        &[
            ("x-loamz-catalogs", only),
            ("content-type", "application/json"),
        ],
    )
    .await
}

async fn a_narrowed_request_sees_and_queries_only_what_it_named(s: Server) {
    let ws = s.acme().await;
    let sales = s.make(&ws, &ana(), "catalog", "", "sales").await;
    let hr = s.make(&ws, &ana(), "catalog", "", "hr").await;
    let people = s.make(&ws, &ana(), "schema", &hr, "main").await;
    let salaries = s.table(&ws, &ana(), &people, "salaries", "normal").await;
    let all = format!("/api/v1/workspaces/{ws}/securables");

    // Ana made and owns both. Narrowed to sales, hr is not there: not listed, not reachable by id, not walked into, not found by search.
    let listed = limited(&s, "GET", &all, &sales, Value::Null).await;
    assert_eq!(listed.status, 200, "{}", listed.text());
    assert!(
        listed.text().contains("sales") && !listed.text().contains("\"hr\""),
        "{}",
        listed.text()
    );
    for id in [&hr, &people, &salaries] {
        let got = limited(&s, "GET", &format!("{all}/{id}"), &sales, Value::Null).await;
        assert_eq!(got.status, 404, "{}", got.text());
    }
    let found = limited(
        &s,
        "GET",
        &format!("/api/v1/workspaces/{ws}/search?q=salar"),
        &sales,
        Value::Null,
    )
    .await;
    assert!(!found.text().contains("salaries"), "{}", found.text());
    let asked = limited(
        &s,
        "POST",
        &format!("/api/v1/workspaces/{ws}/sql/statements"),
        &sales,
        json!({"sql": "SELECT * FROM hr.main.salaries"}),
    )
    .await;
    assert_eq!(asked.status, 404, "{}", asked.text());

    // Named: reachable again. Empty: nothing at all. A header can only take away.
    let named = limited(&s, "GET", &format!("{all}/{salaries}"), &hr, Value::Null).await;
    assert_eq!(named.status, 200, "{}", named.text());
    let none = limited(&s, "GET", &format!("{all}/{sales}"), "", Value::Null).await;
    assert_eq!(none.status, 404, "{}", none.text());
}
both!(a_narrowed_request_sees_and_queries_only_what_it_named);
