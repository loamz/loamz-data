//! The workspace's event feed: who is told what happened, and who is not.

#![allow(clippy::unwrap_used)]

use serde_json::Value;

use crate::common::{Server, ana, bob, cy, fresh_db, server};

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

async fn feed(s: &Server, ws: &str, who: &crate::common::Who, query: &str) -> Value {
    let r = s
        .get(&format!("/api/v1/workspaces/{ws}/events{query}"), who)
        .await;
    assert_eq!(r.status, 200, "{}", r.text());
    r.json()
}

async fn a_file_arriving_is_told_only_to_those_who_may_read_it(s: Server) {
    let ws = s.acme().await;
    s.assign(&ws, &[&bob(), &cy()]).await;
    let catalog = s.make(&ws, &ana(), "catalog", "", "lake").await;
    let schema = s.make(&ws, &ana(), "schema", &catalog, "raw").await;
    let volume = s.make(&ws, &ana(), "volume", &schema, "inbox").await;
    s.grant(&ws, &ana(), &catalog, &bob().id(), "reader").await;

    // From now on: a cursor, and nothing before it.
    let start = feed(&s, &ws, &bob(), "?latest=true").await["next"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(
        s.upload(&ws, &volume, "a.csv", &ana(), b"1,2").await.status,
        200
    );

    let told = feed(&s, &ws, &bob(), &format!("?after={start}")).await;
    let items = told["items"].as_array().unwrap();
    assert_eq!(items.len(), 1, "{told}");
    assert_eq!(items[0]["kind"], "file.arrived");
    assert_eq!(items[0]["subject"]["type"], "volume");
    assert_eq!(items[0]["detail"], "a.csv");
    // The one who did it is not told about its own action; the one who may not read the volume is told nothing.
    assert!(
        feed(&s, &ws, &ana(), &format!("?after={start}")).await["items"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert!(
        feed(&s, &ws, &cy(), &format!("?after={start}")).await["items"]
            .as_array()
            .unwrap()
            .is_empty()
    );

    // A reader that kept the cursor is told only what is new, and a kind that is not offered is refused.
    let next = told["next"].as_str().unwrap().to_owned();
    assert_eq!(
        s.upload(&ws, &volume, "b.csv", &ana(), b"3,4").await.status,
        200
    );
    let more = feed(
        &s,
        &ws,
        &bob(),
        &format!("?after={next}&kinds=file.arrived"),
    )
    .await;
    assert_eq!(more["items"].as_array().unwrap().len(), 1, "{more}");
    assert_eq!(more["items"][0]["detail"], "b.csv");
    let refused = s
        .get(
            &format!("/api/v1/workspaces/{ws}/events?kinds=nonsense"),
            &bob(),
        )
        .await;
    assert_eq!(refused.status, 400);
}
both!(a_file_arriving_is_told_only_to_those_who_may_read_it);
