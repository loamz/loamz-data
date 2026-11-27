//! Serving endpoint catalog and compute behaviour on both databases.

#![allow(clippy::unwrap_used)]

use crate::common::{Server, ana, bob, fresh_db, server};
use serde_json::{Value, json};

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

fn definition() -> Value {
    json!({"model": "ml.models.score", "alias": "champion"})
}

async fn schema(s: &Server, ws: &str) -> String {
    let catalog = s.make(ws, &ana(), "catalog", "", "ml").await;
    s.make(ws, &ana(), "schema", &catalog, "models").await
}

async fn endpoint_catalog_lifecycle(s: Server) {
    let ws = s.acme().await;
    s.assign(&ws, &[&bob()]).await;
    let schema = schema(&s, &ws).await;
    let securables = format!("/api/v1/workspaces/{ws}/securables");
    let draft = |definition| json!({"kind": "endpoint", "parent_id": schema, "name": "predictions", "definition": definition});

    for invalid in [
        Value::Null,
        json!({"model": "ml.models.score"}),
        json!({"model": "ml.models.score", "version": "1", "alias": "champion"}),
        json!({"model": "https://example.test", "alias": "champion"}),
        json!({"model": "ml.models.score", "version": "-1"}),
        json!({"model": "ml.models.score", "alias": "champion", "min_instances": 2}),
        json!({"model": "ml.models.score", "alias": "champion", "env": {"PYTHONPATH": "value"}}),
    ] {
        let reply = s.post(&securables, &ana(), draft(invalid)).await;
        assert_eq!(reply.status, 400, "{}", reply.text());
    }
    assert_eq!(
        s.post(&securables, &bob(), draft(definition()))
            .await
            .status,
        404
    );
    let made = s.post(&securables, &ana(), draft(definition())).await;
    assert_eq!(made.status, 201, "{}", made.text());
    let made = made.json();
    let id = made["id"].as_str().unwrap();
    let endpoint = format!("/api/v1/workspaces/{ws}/serving/{id}");
    let initial = s.get(&endpoint, &ana()).await;
    assert_eq!(initial.status, 200, "{}", initial.text());
    assert_eq!(initial.json()["definition"]["memory_mb"], 1024);
    assert_eq!(s.get(&endpoint, &bob()).await.status, 404);

    s.grant(&ws, &ana(), &schema, "user:bob", "reader").await;
    let replacement = json!({"model": "ml.models.score", "version": "2", "cpu_millis": 1500});
    assert_eq!(s.get(&endpoint, &bob()).await.status, 200);
    assert_eq!(
        s.put(&endpoint, &bob(), replacement.clone()).await.status,
        404
    );
    assert_eq!(s.put(&endpoint, &ana(), replacement).await.status, 204);
    assert_eq!(
        s.get(&endpoint, &ana()).await.json()["definition"]["version"],
        "2"
    );

    assert_eq!(
        s.delete(&format!("{securables}/{id}"), &ana()).await.status,
        202
    );
    assert_eq!(s.get(&endpoint, &ana()).await.status, 404);
}
both!(endpoint_catalog_lifecycle);
