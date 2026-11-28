//! What the framed `MLflow` screens may ask (proposal 0011, stage 3). The page's calls arrive at the door as the person its cookie stands for,
//! and each is turned into one of the gateway's own operations, so it gets exactly the checks and the name changes a call from the client
//! gets. The frame only reads: every operation that writes is refused here, and what `MLflow` offers that we do not govern yet (evaluation
//! datasets, scorers, issues, trace metrics) answers with an empty list, which tells nobody anything. Anything not named below is 404.

use axum::{
    Json,
    body::Bytes,
    http::{HeaderValue, header},
    response::{IntoResponse, Response},
};
use reqwest::Method;
use serde_json::{Value, json};

use super::{
    api::{Refused, pairs},
    artifacts,
    model::{self, Op},
    service::{self, query_of, send},
    store,
};
use crate::{
    ai::gateway::playground,
    governance::context::WsCtx,
    kernel::{authz::Privilege, error::Error, state::Shared},
};

/// The operations the frame may do: reads only.
const READS: [Op; 29] = [
    Op::Version,
    Op::ServerInfo,
    Op::ExperimentGet,
    Op::ExperimentGetByName,
    Op::ExperimentSearch,
    Op::RunGet,
    Op::RunSearch,
    Op::MetricHistory,
    Op::LoggedModelSearch,
    Op::TraceGet,
    Op::TraceBatchGet,
    Op::TraceSearch,
    Op::RegisteredModelGet,
    Op::RegisteredModelSearch,
    Op::ModelVersionGet,
    Op::ModelVersionSearch,
    Op::SkillGet,
    Op::SkillSearch,
    Op::SkillVersionGet,
    Op::SkillVersionSearch,
    Op::SkillAliasGet,
    Op::McpServerGet,
    Op::McpServerSearch,
    Op::McpServerEndpointSearchAll,
    Op::McpServerVersionSearch,
    Op::McpServerVersionGet,
    Op::McpServerEndpointSearch,
    Op::McpServerEndpointGet,
    Op::McpServerAliasGet,
];

/// What the UI is answered with for a feature we do not govern yet: nothing, in the shape it expects.
fn empty(below: &str) -> Option<Value> {
    Some(match below {
        "ajax-api/3.0/mlflow/issues/search" => json!({"issues": []}),
        "ajax-api/3.0/mlflow/scorers/list" => json!({"scorers": []}),
        "ajax-api/3.0/mlflow/datasets/search" => json!({"datasets": []}),
        "ajax-api/3.0/mlflow/traces/metrics" => json!({"data_points": []}),
        "ajax-api/2.0/mlflow/traces" => json!({"traces": []}),
        _ => return None,
    })
}

fn missing() -> Refused {
    Refused(Error::NotFound("not found".into()))
}

/// The request body for a search the UI makes as a `GET`: its query, as the JSON the gateway's search takes.
fn search_body(query: &[(String, String)]) -> Value {
    let mut body = serde_json::Map::new();
    for (key, value) in query {
        match key.as_str() {
            "max_results" => {
                if let Ok(n) = value.parse::<i64>() {
                    body.insert(key.clone(), json!(n));
                }
            }
            "filter" | "view_type" => {
                body.insert(key.clone(), json!(value));
            }
            _ => {}
        }
    }
    Value::Object(body)
}

/// The two GraphQL queries the run and experiment pages send, word for word. A request is answered only if its query is one of these.
const QUERIES: [(&str, &str); 2] = [
    (
        "MlflowGetExperimentQuery",
        include_str!("graphql/MlflowGetExperimentQuery.graphql"),
    ),
    ("GetRun", include_str!("graphql/GetRun.graphql")),
];

/// A query with its white space made one, so a reformatted copy of the same text still matches and nothing else does.
fn squash(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Takes what is internal out of an answer: the workspace's prefix on names, and where `MLflow` keeps files.
fn tidy(value: &mut Value) {
    match value {
        Value::Object(map) => {
            for (key, inner) in map.iter_mut() {
                if key == "artifactLocation" || key == "artifactUri" {
                    *inner = Value::String(String::new());
                } else {
                    tidy(inner);
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(tidy),
        _ => {}
    }
}

/// One of the two queries, for an experiment or a run the caller may see. The query is the one we know, so what comes back is what the
/// page needs and nothing else; only the id in it is the caller's.
async fn graphql(app: &Shared, c: &WsCtx, body: &Value) -> Result<Value, Error> {
    let name = body["operationName"].as_str().ok_or_else(missing_error)?;
    let (_, known) = QUERIES
        .iter()
        .find(|(n, _)| *n == name)
        .ok_or_else(missing_error)?;
    if squash(body["query"].as_str().unwrap_or_default()) != squash(known) {
        return Err(missing_error());
    }
    let (key, field) = if name == "GetRun" {
        ("data", "runId")
    } else {
        ("input", "experimentId")
    };
    let variables = body["variables"].as_object().ok_or_else(missing_error)?;
    let inner = variables
        .get(key)
        .and_then(Value::as_object)
        .filter(|_| variables.len() == 1)
        .ok_or_else(missing_error)?;
    let id = inner
        .get(field)
        .and_then(Value::as_str)
        .filter(|_| inner.len() == 1)
        .ok_or_else(missing_error)?;
    if name == "GetRun" {
        service::run_for(app, c, id, Privilege::Select).await?;
    } else {
        service::experiment_for(app, c, id, Privilege::Select).await?;
    }
    let clean = json!({"operationName": name, "query": known, "variables": {key: {field: id}}});
    let answer = send(app, Method::POST, "graphql", &[], Some(&clean)).await?;
    // The workspace's prefix is on every upstream name; people see the names they gave.
    let text = answer
        .to_string()
        .replace(&format!("{}.", c.workspace.id), "");
    let mut answer: Value = serde_json::from_str(&text)
        .map_err(|_| Error::Internal("a GraphQL answer was not JSON".into()))?;
    tidy(&mut answer);
    Ok(answer)
}

fn missing_error() -> Error {
    Error::NotFound("not found".into())
}

/// A run's experiment, as `MLflow` numbers it (a run and its experiment share one catalog object): after the caller's right to see it.
async fn experiment_of_run(app: &Shared, c: &WsCtx, run: &str) -> Result<String, Error> {
    let sid = service::run_for(app, c, run, Privilege::Select).await?.id;
    store::upstream_of(app.db.pool(), &c.workspace.id, "experiment", &sid)
        .await?
        .ok_or_else(|| Error::NotFound("not found".into()))
}

/// The experiment a trace is in, the same way.
async fn experiment_of_trace(app: &Shared, c: &WsCtx, trace: &str) -> Result<String, Error> {
    let sid = store::securable_of(app.db.pool(), &c.workspace.id, "trace", trace)
        .await?
        .ok_or_else(|| Error::NotFound("not found".into()))?;
    service::secure(app, c, &sid, Privilege::Select).await?;
    store::upstream_of(app.db.pool(), &c.workspace.id, "experiment", &sid)
        .await?
        .ok_or_else(|| Error::NotFound("not found".into()))
}

/// Answers one call of the framed page. `below` is the path under `/mlflow-ui/`.
pub(super) async fn serve(
    app: &Shared,
    c: &WsCtx,
    method: &str,
    below: &str,
    query: Option<String>,
    body: &[u8],
) -> Response {
    let outcome = super::native::within(
        app,
        &c.workspace.id,
        answer(app, c, method, below, query, body),
    )
    .await;
    match outcome {
        Ok(response) => response,
        Err(refused) => refused.into_response(),
    }
}

/// Is this call about traces, sessions or the numbers made from them? Those are private to who made them.
fn about_traces(below: &str) -> bool {
    below.split('/').any(|part| {
        part.contains("trace")
            || part.contains("session")
            || part == "issues"
            || part.starts_with("get-trace")
    })
}

/// The calls that are not one of the gateway's operations but are built from its checks: files of a run or trace, charts of several runs, and
/// GraphQL. None when the call is not one of these.
async fn special(
    app: &Shared,
    c: &WsCtx,
    method: &str,
    below: &str,
    query: &[(String, String)],
    json_body: &Value,
    native: bool,
) -> Result<Option<Response>, Refused> {
    match (method, below) {
        ("GET", "ajax-api/2.0/mlflow/artifacts/list") => {
            let run = query_of(query, "run_id")
                .or_else(|| query_of(query, "run_uuid"))
                .ok_or_else(missing)?;
            let experiment = experiment_of_run(app, c, run).await?;
            let relative = query_of(query, "path").unwrap_or("");
            let at = if relative.is_empty() {
                format!("{experiment}/{run}/artifacts")
            } else {
                format!("{experiment}/{run}/artifacts/{relative}")
            };
            let mut listing = artifacts::list(app, c, &[("path".into(), at)]).await?;
            listing["root_uri"] = json!("");
            return Ok(Some(Json(listing).into_response()));
        }
        ("GET", "ajax-api/3.0/mlflow/get-trace-artifact") => {
            let trace = query_of(query, "request_id")
                .or_else(|| query_of(query, "trace_id"))
                .ok_or_else(missing)?;
            let experiment = experiment_of_trace(app, c, trace).await?;
            let (stream, size) = artifacts::get(
                app,
                c,
                &format!("{experiment}/traces/{trace}/artifacts/traces.json"),
            )
            .await?;
            let mut res = Response::new(stream);
            let h = res.headers_mut();
            h.insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static("application/json"),
            );
            h.insert(header::CONTENT_LENGTH, HeaderValue::from(size));
            return Ok(Some(res));
        }
        ("GET", "ajax-api/2.0/mlflow/metrics/get-history-bulk") if !native => {
            // Several runs' metric values for the charts: every run named must be one the caller may see.
            let runs: Vec<&str> = query
                .iter()
                .filter(|(k, _)| k == "run_id")
                .map(|(_, v)| v.as_str())
                .collect();
            if runs.is_empty() || runs.len() > 100 {
                return Err(Error::Invalid("name between 1 and 100 runs".into()).into());
            }
            for run in &runs {
                service::run_for(app, c, run, Privilege::Select).await?;
            }
            let pairs: Vec<(&str, &str)> = query
                .iter()
                .map(|(k, v)| (k.as_str(), v.as_str()))
                .collect();
            let history = send(
                app,
                Method::GET,
                "api/2.0/mlflow/metrics/get-history-bulk",
                &pairs,
                None,
            )
            .await?;
            return Ok(Some(Json(history).into_response()));
        }
        ("POST", "graphql") if !native => {
            return Ok(Some(
                Json(graphql(app, c, json_body).await?).into_response(),
            ));
        }
        _ => {}
    }
    Ok(None)
}

async fn answer(
    app: &Shared,
    c: &WsCtx,
    method: &str,
    below: &str,
    query: Option<String>,
    body: &[u8],
) -> Result<Response, Refused> {
    let raw_query = query.clone();
    let query = pairs(query);
    let json_body: Value = if body.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(body).map_err(|_| Error::Invalid("the body is not JSON".into()))?
    };
    // `MLflow` decides everything but what is about traces, which are private to the person who made them (a rule it cannot express): those
    // stay with this server's own per-person checks, as before.
    let native = super::native::enabled(app) && !about_traces(below);
    if let Some(v) = empty(below)
        .filter(|_| method == "GET" || method == "POST")
        .filter(|_| !native)
    {
        return Ok(Json(v).into_response());
    }
    // Its gateway is ours: the Playground's calls go through our own door (access, budgets, usage), and none of its administration is reachable.
    if playground::about(below) {
        let call = playground::allowed(method, below).ok_or_else(missing)?;
        return Ok(playground::serve(app, c, call, &Bytes::copy_from_slice(body)).await?);
    }
    if let Some(done) = special(app, c, method, below, &query, &json_body, native).await? {
        return Ok(done);
    }
    if native {
        // `MLflow` decides, by the roles this server wrote for the person (see `native::sync_person`).
        return Ok(super::native::pass(app, c, method, below, raw_query.as_deref(), body).await);
    }
    // Everything else is one of the gateway's operations, read-only, under the path the client would use.
    let rest = below.strip_prefix("ajax-api/").ok_or_else(missing)?;
    let gateway = format!("api/{rest}");
    let as_method = if method == "GET" && gateway.ends_with("experiments/search") {
        "POST"
    } else {
        method
    };
    let op = model::route(as_method, &gateway).ok_or_else(missing)?;
    if !READS.contains(&op) {
        return Err(missing());
    }
    let body = if as_method == method {
        json_body
    } else {
        search_body(&query)
    };
    let mut query = query;
    match op {
        // The gateway lists models in name order; the page's own order and paging are not offered.
        Op::RegisteredModelSearch => query.retain(|(k, _)| k != "order_by" && k != "page_token"),
        // The page asks which models a run made; the gateway lists the versions of one named model, so for anything else the answer is none.
        Op::ModelVersionSearch
            if !query_of(&query, "filter").is_some_and(|f| f.starts_with("name='")) =>
        {
            return Ok(Json(json!({"model_versions": []})).into_response());
        }
        _ => {}
    }
    let mut answer = service::handle(app, c, op, gateway.trim_matches('/'), &query, &body).await?;
    if op == Op::ServerInfo {
        // What the page may offer is told by this answer: its AI Gateway needs `MLflow`'s own access control (its Playground is served by `ai::gateway::playground`), so without it the gateway is switched off where `MLflow` looks.
        answer["features_enabled"]["gateway"] = json!(false);
    }
    Ok(match answer {
        Value::String(text) => {
            ([(header::CONTENT_TYPE, "text/plain; charset=utf-8")], text).into_response()
        }
        other => Json(other).into_response(),
    })
}
