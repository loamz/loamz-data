//! Calls of a model that the server makes itself, as a person, for something the person asked for (a knowledge base's embeddings and graph).
//! The same checks as the door: the endpoint must be one the person may use, their roles in MLflow are brought up to date, the budgets that cover
//! them must not be used up, and the call goes to MLflow as them, so its traces name them and its usage counts. Nothing here is a model of ours.

use std::{sync::Arc, time::Duration};

use async_trait::async_trait;
use serde_json::{Value, json};

use super::door::{before_call, ensure_synced, usable};
use crate::{
    ai::mlflow::{
        gateway_access,
        gateway_client::{enabled, invoke, not_set_up},
    },
    governance::{context::WsCtx, orgs::service as orgs, workspaces::service as workspaces},
    kernel::{
        error::{Error, Result},
        models::{Asker, Embedded, EndpointKind, Models},
        state::App,
    },
};

/// How many times a call that a provider throttled (429) is made, and how long the first wait is (it doubles; a `Retry-After` is honoured up to
/// `LONGEST_WAIT`).
const ATTEMPTS: u32 = 5;
const FIRST_WAIT: Duration = Duration::from_millis(250);
const LONGEST_WAIT: Duration = Duration::from_secs(10);
const MAX_ANSWER: usize = 64 * 1024 * 1024;

/// The gateway as the server's models: what `App.models` holds.
pub struct Gateway;

/// Gives the app the gateway's models (called once at start, after `App::new`).
pub fn attach(app: &mut App) {
    app.models = Some(Arc::new(Gateway));
}

#[async_trait]
impl Models for Gateway {
    async fn require(
        &self,
        app: &App,
        who: &Asker<'_>,
        name: &str,
        kind: EndpointKind,
    ) -> Result<()> {
        require(app, &context(app, who).await?, name, kind.as_str()).await
    }

    async fn embed(
        &self,
        app: &App,
        who: &Asker<'_>,
        name: &str,
        inputs: &[String],
    ) -> Result<Embedded> {
        embed(app, &context(app, who).await?, name, inputs).await
    }

    async fn complete(
        &self,
        app: &App,
        who: &Asker<'_>,
        name: &str,
        instruction: &str,
        text: &str,
        max_tokens: u32,
    ) -> Result<String> {
        complete(
            app,
            &context(app, who).await?,
            name,
            instruction,
            text,
            max_tokens,
        )
        .await
    }
}

/// What the door knows of a request, worked out again for a person who is not at the door now.
async fn context(app: &App, who: &Asker<'_>) -> Result<WsCtx> {
    let (workspace, standing) = workspaces::open(app, who.identity, who.workspace).await?;
    let sides = orgs::sides(app, who.identity, &workspace.org_id).await?;
    Ok(WsCtx {
        identity: who.identity.clone(),
        workspace,
        standing,
        sides,
        params: std::collections::HashMap::new(),
    })
}

fn gone() -> Error {
    Error::NotFound("not found".into())
}

/// The endpoint of this name and kind, if the caller may use it.
async fn endpoint(app: &App, c: &WsCtx, name: &str, kind: &str) -> Result<Value> {
    if !enabled(app) {
        return Err(not_set_up());
    }
    let found = usable(app, c)
        .await?
        .into_iter()
        .find(|e| e["name"] == name)
        .ok_or_else(gone)?;
    let id = found["endpoint_id"].as_str().unwrap_or_default();
    let (_, actual) = gateway_access::meta(app, &c.workspace.id, id)
        .await?
        .unwrap_or_else(|| (String::new(), "chat".into()));
    if actual != kind {
        return Err(gone());
    }
    Ok(found)
}

/// Is there an endpoint of this name and kind that the caller may use? Said as a plain refusal of the input, for a form.
///
/// # Errors
/// The gateway is not set up, or there is no such endpoint for this person (the same answer for one that is not theirs).
async fn require(app: &App, c: &WsCtx, name: &str, kind: &str) -> Result<()> {
    endpoint(app, c, name, kind)
        .await
        .map(drop)
        .map_err(|e| match e {
            Error::NotFound(_) => Error::Invalid(format!(
                "there is no {kind} endpoint called {name} that you may use"
            )),
            other => other,
        })
}

fn model_of(endpoint: &Value) -> String {
    endpoint["model_mappings"][0]["model_definition"]["model_name"]
        .as_str()
        .unwrap_or_default()
        .to_owned()
}

fn problem(status: u16, body: &[u8]) -> Error {
    let said: Value = serde_json::from_slice(body).unwrap_or(Value::Null);
    let detail = said["error"]["message"]
        .as_str()
        .or_else(|| said["message"].as_str())
        .or_else(|| said["detail"].as_str())
        .unwrap_or_default();
    let detail: String = detail.chars().take(200).collect();
    match status {
        401..=404 => gone(),
        429 => Error::TooManyRequests(
            "the model's provider is limiting requests; try again in a while".into(),
        ),
        400..=499 => Error::Invalid(format!("the model refused the request: {detail}")),
        _ => Error::Unavailable(format!("the model's provider answered {status}: {detail}")),
    }
}

/// One call to a path below MLflow, as the person, with the throttling answers waited out.
async fn call(app: &App, c: &WsCtx, path: &str, payload: &Value) -> Result<Value> {
    let body = serde_json::to_vec(payload)
        .map_err(|_| Error::Internal("could not encode a model call".into()))?;
    let mut wait = FIRST_WAIT;
    for attempt in 1..=ATTEMPTS {
        let reply = invoke(
            app,
            &c.workspace.id,
            &c.identity.subject,
            path,
            body.clone(),
            "application/json",
        )
        .await?;
        let status = reply.status().as_u16();
        let asked = reply
            .headers()
            .get(reqwest::header::RETRY_AFTER)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.trim().parse::<u64>().ok())
            .map(Duration::from_secs);
        let bytes = reply
            .bytes()
            .await
            .map_err(|_| Error::Unavailable("MLflow did not finish its answer".into()))?;
        if bytes.len() > MAX_ANSWER {
            return Err(Error::Unavailable("the model's answer is too large".into()));
        }
        if (200..300).contains(&status) {
            return serde_json::from_slice(&bytes)
                .map_err(|_| Error::Unavailable("the model's answer was not JSON".into()));
        }
        if status == 429 && attempt < ATTEMPTS {
            tokio::time::sleep(asked.unwrap_or(wait).min(LONGEST_WAIT)).await;
            wait *= 2;
            continue;
        }
        return Err(problem(status, &bytes));
    }
    Err(Error::Internal("a model call made no attempt".into()))
}

/// Vectors for these texts from an embedding endpoint, as the caller.
///
/// # Errors
/// The endpoint is not the caller's (`NotFound`), a budget is used up, the provider refused or kept throttling, or its answer was not one
/// vector of numbers per text.
#[allow(clippy::cast_possible_truncation)]
async fn embed(app: &App, c: &WsCtx, name: &str, inputs: &[String]) -> Result<Embedded> {
    let found = endpoint(app, c, name, "embedding").await?;
    ensure_synced(app, c).await?;
    before_call(app, c, found["endpoint_id"].as_str().unwrap_or_default()).await?;
    let answer = call(
        app,
        c,
        &format!("gateway/{name}/mlflow/invocations"),
        &json!({"input": inputs}),
    )
    .await?;
    let bad =
        || Error::Unavailable("the embedding endpoint did not answer one vector per text".into());
    let mut rows: Vec<(usize, Vec<f32>)> = Vec::new();
    for (position, row) in answer["data"]
        .as_array()
        .ok_or_else(bad)?
        .iter()
        .enumerate()
    {
        let index = row["index"]
            .as_u64()
            .and_then(|i| usize::try_from(i).ok())
            .unwrap_or(position);
        let vector: Vec<f32> = row["embedding"]
            .as_array()
            .ok_or_else(bad)?
            .iter()
            .map(|n| n.as_f64().map(|f| f as f32).filter(|f| f.is_finite()))
            .collect::<Option<_>>()
            .ok_or_else(bad)?;
        rows.push((index, vector));
    }
    rows.sort_by_key(|(index, _)| *index);
    let well_formed = rows.len() == inputs.len()
        && rows
            .iter()
            .enumerate()
            .all(|(i, (index, v))| *index == i && !v.is_empty())
        && rows.windows(2).all(|w| w[0].1.len() == w[1].1.len());
    if !well_formed {
        return Err(bad());
    }
    Ok(Embedded {
        vectors: rows.into_iter().map(|(_, v)| v).collect(),
        model: model_of(&found),
    })
}

/// What a chat endpoint answers to one instruction and one text, as the caller.
///
/// # Errors
/// As `embed`, and an answer with no text.
async fn complete(
    app: &App,
    c: &WsCtx,
    name: &str,
    instruction: &str,
    text: &str,
    max_tokens: u32,
) -> Result<String> {
    let found = endpoint(app, c, name, "chat").await?;
    ensure_synced(app, c).await?;
    before_call(app, c, found["endpoint_id"].as_str().unwrap_or_default()).await?;
    let answer = call(
        app,
        c,
        "gateway/mlflow/v1/chat/completions",
        &json!({
            "model": name,
            "messages": [
                {"role": "system", "content": instruction},
                {"role": "user", "content": text},
            ],
            "temperature": 0,
            "max_tokens": max_tokens,
            "stream": false,
        }),
    )
    .await?;
    answer["choices"][0]["message"]["content"]
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| Error::Unavailable("the chat endpoint answered with no text".into()))
}
