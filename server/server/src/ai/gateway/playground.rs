//! `MLflow`'s own Playground, through our door (proposal 0015). The framed `MLflow` page lists the endpoints it may query
//! (`ajax-api/3.0/mlflow/gateway/endpoints/list`) and sends a message to `gateway/mlflow/v1/chat/completions`. Neither goes to `MLflow` as it is:
//! the list is what [`super::door::usable`] says this person may use, in `MLflow`'s shape and without what is not theirs (provider keys, who made
//! the endpoint), and a message takes the same path as a call to the gateway's own door ([`super::door::forward`]): access, budgets, `MLflow`
//! as the person (its roles, its trace under their name), the usage rollup. `MLflow`'s gateway administration (keys, endpoints, budgets, guardrails,
//! usage) is never reachable from the page: those stay in the console's AI Gateway page, with its audit entries.

use axum::{Json, body::Bytes, response::Response};
use serde_json::{Map, Value, json};

use super::door::{forward, usable};
use crate::{
    ai::mlflow::{
        gateway_access,
        gateway_client::{enabled, not_set_up},
    },
    governance::context::WsCtx,
    kernel::{error::Result, state::App},
};

/// What the page may ask of the gateway.
#[derive(Debug, PartialEq, Eq)]
pub enum Call {
    /// The endpoints the person may use.
    Endpoints,
    /// A message to a chat endpoint (`model` is its name).
    Chat,
}

/// Is this call (a path below `/mlflow-ui/`) about `MLflow`'s gateway at all? Then nothing but [`allowed`] gets through.
#[must_use]
pub fn about(below: &str) -> bool {
    below.split('/').any(|part| part == "gateway")
}

/// The calls of the Playground that are served; None for every other call about the gateway. (The "Query endpoint" box of an endpoint's own page is
/// not: that page is `MLflow`'s gateway administration, and the box posts to the site's root, where the page's cookie is not sent.)
#[must_use]
pub fn allowed(method: &str, below: &str) -> Option<Call> {
    match (method, below.trim_matches('/')) {
        ("GET", "ajax-api/3.0/mlflow/gateway/endpoints/list") => Some(Call::Endpoints),
        ("POST", "gateway/mlflow/v1/chat/completions") => Some(Call::Chat),
        _ => None,
    }
}

/// Copies only the named keys of an object.
fn keep(from: &Value, keys: &[&str]) -> Map<String, Value> {
    keys.iter()
        .filter_map(|k| Some(((*k).to_owned(), from.get(*k)?.clone())))
        .collect()
}

/// An endpoint as the page may see it: what it is called, and which provider and model answer. Not the provider key (its id or name), nor who
/// made or changed anything, nor the experiment `MLflow` keeps its traces in.
#[must_use]
pub fn shown(endpoint: &Value) -> Value {
    let mut out = keep(
        endpoint,
        &[
            "endpoint_id",
            "name",
            "created_at",
            "last_updated_at",
            "routing_strategy",
        ],
    );
    let mappings: Vec<Value> = endpoint["model_mappings"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|m| {
            let mut mapping = keep(
                m,
                &[
                    "mapping_id",
                    "endpoint_id",
                    "linkage_type",
                    "weight",
                    "fallback_order",
                    "created_at",
                ],
            );
            mapping.insert(
                "model_definition".into(),
                Value::Object(keep(
                    &m["model_definition"],
                    &[
                        "model_definition_id",
                        "name",
                        "provider",
                        "model_name",
                        "created_at",
                        "last_updated_at",
                    ],
                )),
            );
            Value::Object(mapping)
        })
        .collect();
    out.insert("model_mappings".into(), Value::Array(mappings));
    Value::Object(out)
}

/// Answers one allowed call, as the person.
///
/// # Errors
/// The gateway is not set up; the endpoint is not one the person may use (`NotFound`, the same answer as for one that does not exist); a budget
/// is used up (`TooManyRequests`); `MLflow` did not answer.
pub async fn serve(app: &App, c: &WsCtx, call: Call, body: &Bytes) -> Result<Response> {
    if !enabled(app) {
        return Err(not_set_up());
    }
    match call {
        Call::Chat => forward(app, c, body, false).await,
        Call::Endpoints => {
            // Only what can answer a message: an embedding endpoint is not offered to a chat box.
            let mut list = Vec::new();
            for e in usable(app, c).await? {
                let id = e["endpoint_id"].as_str().unwrap_or_default();
                let kind = gateway_access::meta(app, &c.workspace.id, id)
                    .await?
                    .map_or_else(|| "chat".to_owned(), |(_, kind)| kind);
                if kind == "chat" {
                    list.push(shown(&e));
                }
            }
            Ok(json_response(json!({"endpoints": list})))
        }
    }
}

fn json_response(value: Value) -> Response {
    use axum::response::IntoResponse;
    let mut response = Json(value).into_response();
    response.headers_mut().insert(
        axum::http::header::CACHE_CONTROL,
        axum::http::HeaderValue::from_static("no-store"),
    );
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_playgrounds_own_calls_are_served() {
        assert_eq!(
            allowed("GET", "ajax-api/3.0/mlflow/gateway/endpoints/list"),
            Some(Call::Endpoints)
        );
        assert_eq!(
            allowed("POST", "gateway/mlflow/v1/chat/completions"),
            Some(Call::Chat)
        );
        for (method, path) in [
            ("GET", "ajax-api/3.0/mlflow/gateway/secrets/list"),
            ("POST", "ajax-api/3.0/mlflow/gateway/secrets/create"),
            ("POST", "ajax-api/3.0/mlflow/gateway/endpoints/create"),
            ("DELETE", "ajax-api/3.0/mlflow/gateway/endpoints/delete"),
            ("GET", "ajax-api/3.0/mlflow/gateway/budgets/list"),
            ("POST", "gateway/mlflow/v1/embeddings"),
            ("POST", "gateway/assistant/mlflow/invocations"),
            ("GET", "gateway/mlflow/v1/chat/completions"),
            ("POST", "ajax-api/3.0/mlflow/gateway/endpoints/list"),
        ] {
            assert!(
                about(path) && allowed(method, path).is_none(),
                "{method} {path}"
            );
        }
        assert!(!about("ajax-api/2.0/mlflow/runs/search"));
    }

    #[test]
    fn an_endpoint_is_shown_without_its_key_or_makers() {
        let raw = json!({
            "endpoint_id": "e-1", "name": "chat", "created_by": "ana", "last_updated_by": "ana", "experiment_id": "1",
            "model_mappings": [{
                "mapping_id": "m-1", "endpoint_id": "e-1", "weight": 1.0, "created_by": "ana",
                "model_definition": {"model_definition_id": "d-1", "name": "chat-1", "provider": "openai", "model_name": "gpt-4o-mini",
                                     "secret_id": "s-1", "secret_name": "provider", "created_by": "ana"},
            }],
        });
        let seen = shown(&raw);
        let text = seen.to_string();
        for hidden in ["s-1", "created_by", "ana", "experiment_id", "secret"] {
            assert!(!text.contains(hidden), "{hidden} in {text}");
        }
        assert_eq!(seen["name"], "chat");
        assert_eq!(
            seen["model_mappings"][0]["model_definition"]["model_name"],
            "gpt-4o-mini"
        );
    }
}
