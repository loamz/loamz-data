//! What the gateway was used for (proposal 0015): who called which endpoint, with how many tokens, at what cost. MLflow writes a trace for every
//! call; a rollup copies the facts into `gateway_calls` once per trace. Cost is estimated from token counts with a price table (per million
//! tokens, USD): MLflow's own cost needs a model it knows, and a self-hosted model has no price, so unknown models cost nothing here.

use std::time::Duration;

use reqwest::Method;
use serde_json::{Value, json};
use sqlx::Row;

use super::endpoints::endpoints_of;
use crate::{
    ai::mlflow::gateway_client::{call, enabled},
    kernel::{
        error::Result,
        now_ms,
        state::{App, Shared},
    },
};

/// One gateway call, as the rollup keeps it.
#[derive(Clone, Debug, PartialEq)]
pub struct Call {
    pub trace_id: String,
    pub person: String,
    pub endpoint_id: String,
    pub endpoint: String,
    pub at_ms: i64,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub cost_microusd: i64,
    pub latency_ms: i64,
    pub status: String,
}

/// `(model name contains, USD per million input tokens, USD per million output tokens)`, most specific first.
const PRICES: [(&str, f64, f64); 17] = [
    ("gpt-4o-mini", 0.15, 0.6),
    ("gpt-4o", 2.5, 10.0),
    ("gpt-4.1-nano", 0.1, 0.4),
    ("gpt-4.1-mini", 0.4, 1.6),
    ("gpt-4.1", 2.0, 8.0),
    ("o3-mini", 1.1, 4.4),
    ("claude-opus", 15.0, 75.0),
    ("claude-haiku-4", 1.0, 5.0),
    ("claude-3-5-haiku", 0.8, 4.0),
    ("claude-sonnet", 3.0, 15.0),
    ("claude-3-5-sonnet", 3.0, 15.0),
    ("gemini-2.0-flash", 0.1, 0.4),
    ("gemini-1.5-pro", 1.25, 5.0),
    ("text-embedding-3-small", 0.02, 0.0),
    ("text-embedding-3-large", 0.13, 0.0),
    ("text-embedding-ada", 0.1, 0.0),
    ("mistral-large", 2.0, 6.0),
];

/// The cost of a call in millionths of a US dollar; 0 for a model with no price in the table.
#[must_use]
pub fn cost_microusd(model: &str, input_tokens: i64, output_tokens: i64) -> i64 {
    let model = model.to_ascii_lowercase();
    let Some((_, input, output)) = PRICES.iter().find(|(name, ..)| model.contains(name)) else {
        return 0;
    };
    #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
    let micro = (input_tokens as f64 * input + output_tokens as f64 * output).round() as i64;
    micro
}

fn iso_ms(text: &str) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(text)
        .ok()
        .map(|t| t.timestamp_millis())
}

fn seconds_ms(text: &str) -> i64 {
    #[allow(clippy::cast_possible_truncation)]
    let ms = text
        .trim_end_matches('s')
        .parse::<f64>()
        .map_or(0, |s| (s * 1000.0).round() as i64);
    ms
}

/// A call from one of MLflow's traces. A trace with no person or no time is not ours to count.
#[must_use]
pub fn parse_trace(trace: &Value, endpoint_id: &str, endpoint: &str, model: &str) -> Option<Call> {
    let meta = &trace["trace_metadata"];
    let person = meta["mlflow.auth.username"]
        .as_str()
        .filter(|p| !p.is_empty())?;
    let at_ms = iso_ms(trace["request_time"].as_str()?)?;
    let usage: Value = meta["mlflow.trace.tokenUsage"]
        .as_str()
        .and_then(|s| serde_json::from_str(s).ok())
        .unwrap_or(Value::Null);
    let input_tokens = usage["input_tokens"].as_i64().unwrap_or(0);
    let output_tokens = usage["output_tokens"].as_i64().unwrap_or(0);
    Some(Call {
        trace_id: trace["trace_id"].as_str()?.to_owned(),
        person: person.to_owned(),
        endpoint_id: meta["mlflow.gateway.endpointId"]
            .as_str()
            .unwrap_or(endpoint_id)
            .to_owned(),
        endpoint: endpoint.to_owned(),
        at_ms,
        input_tokens,
        output_tokens,
        cost_microusd: cost_microusd(model, input_tokens, output_tokens),
        latency_ms: seconds_ms(trace["execution_duration"].as_str().unwrap_or("0s")),
        status: if trace["state"] == "OK" {
            "ok"
        } else {
            "error"
        }
        .to_owned(),
    })
}

async fn keep(app: &App, ws: &str, c: &Call) -> Result<bool> {
    let done = sqlx::query("INSERT INTO gateway_calls (workspace_id, trace_id, person, endpoint_id, endpoint, at_ms, input_tokens, output_tokens, cost_microusd, latency_ms, status) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11) ON CONFLICT (workspace_id, trace_id) DO NOTHING")
        .bind(ws).bind(&c.trace_id).bind(&c.person).bind(&c.endpoint_id).bind(&c.endpoint).bind(c.at_ms)
        .bind(c.input_tokens).bind(c.output_tokens).bind(c.cost_microusd).bind(c.latency_ms).bind(&c.status)
        .execute(app.db.pool()).await?;
    Ok(done.rows_affected() == 1)
}

/// Copies the new traces of every endpoint of a workspace. Newest first, a page at a time, and it stops at a page with nothing new: older traces
/// were counted before. Returns how many calls are new.
///
/// # Errors
/// MLflow did not answer.
pub async fn sync_workspace(app: &App, ws: &str) -> Result<usize> {
    let mut fresh = 0;
    for e in endpoints_of(app, ws).await? {
        let (Some(id), Some(name), Some(experiment)) = (
            e["endpoint_id"].as_str(),
            e["name"].as_str(),
            e["experiment_id"].as_str(),
        ) else {
            continue;
        };
        let model = e["model_mappings"][0]["model_definition"]["model_name"]
            .as_str()
            .unwrap_or("");
        let mut token: Option<String> = None;
        for _ in 0..5 {
            let mut body = json!({
                "locations": [{"type": "MLFLOW_EXPERIMENT", "mlflow_experiment": {"experiment_id": experiment}}],
                "max_results": 100,
                "order_by": ["timestamp_ms DESC"],
            });
            if let Some(t) = &token {
                body["page_token"] = json!(t);
            }
            let page = call(
                app,
                ws,
                Method::POST,
                "api/3.0/mlflow/traces/search",
                &[],
                Some(&body),
            )
            .await?;
            let mut new_here = 0;
            for trace in page["traces"].as_array().into_iter().flatten() {
                if let Some(c) = parse_trace(trace, id, name, model)
                    && keep(app, ws, &c).await?
                {
                    new_here += 1;
                }
            }
            fresh += new_here;
            token = page["next_page_token"]
                .as_str()
                .filter(|t| !t.is_empty())
                .map(str::to_owned);
            if new_here == 0 || token.is_none() {
                break;
            }
        }
    }
    // Forty days are kept.
    sqlx::query("DELETE FROM gateway_calls WHERE workspace_id = $1 AND at_ms < $2")
        .bind(ws)
        .bind(now_ms() - 40 * 86_400_000)
        .execute(app.db.pool())
        .await?;
    super::budgets::alert_if_over(app, ws).await?;
    Ok(fresh)
}

/// Every workspace that has gateway endpoints, every half minute. Never ends.
pub async fn sync_forever(app: Shared) {
    // Every half minute; the browser test shortens it (`LOAMZ_DATA_GATEWAY_SYNC_SECONDS`).
    let every = std::env::var("LOAMZ_DATA_GATEWAY_SYNC_SECONDS")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .filter(|s| (1..=3600).contains(s))
        .unwrap_or(30);
    loop {
        tokio::time::sleep(Duration::from_secs(every)).await;
        if !enabled(&app) {
            continue;
        }
        let workspaces: Vec<String> =
            match sqlx::query("SELECT DISTINCT workspace_id FROM gateway_endpoint_meta")
                .fetch_all(app.db.pool())
                .await
            {
                Ok(rows) => rows
                    .iter()
                    .filter_map(|r| r.try_get("workspace_id").ok())
                    .collect(),
                Err(e) => {
                    tracing::warn!(error = %e, "gateway usage: could not list workspaces");
                    continue;
                }
            };
        for ws in workspaces {
            if let Err(e) = sync_workspace(&app, &ws).await {
                tracing::warn!(error = %e, workspace = %ws, "gateway usage: could not copy traces");
            }
        }
    }
}

/// One row of a usage answer.
pub struct Row2 {
    pub key: String,
    pub label: String,
    pub requests: i64,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub cost_microusd: i64,
}

/// Usage grouped by person, endpoint or day, for a time range; `only` limits it to one person's calls.
///
/// # Errors
/// A database failure.
pub async fn rollup(
    app: &App,
    ws: &str,
    by: &str,
    since_ms: i64,
    until_ms: i64,
    only: Option<&str>,
) -> Result<Vec<Row2>> {
    let (key, label) = match by {
        "endpoint" => ("endpoint_id", "MAX(endpoint)"),
        "day" => ("(at_ms / 86400000)", "MAX(at_ms)"),
        _ => ("person", "MAX(person)"),
    };
    let sql = format!(
        "SELECT CAST({key} AS TEXT) AS k, CAST({label} AS TEXT) AS l, COUNT(*) AS n, CAST(COALESCE(SUM(input_tokens), 0) AS BIGINT) AS i, CAST(COALESCE(SUM(output_tokens), 0) AS BIGINT) AS o, CAST(COALESCE(SUM(cost_microusd), 0) AS BIGINT) AS c \
         FROM gateway_calls WHERE workspace_id = $1 AND at_ms >= $2 AND at_ms < $3 AND ($4 = '' OR person = $4) GROUP BY {key} ORDER BY {key}"
    );
    let rows = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
        .bind(ws)
        .bind(since_ms)
        .bind(until_ms)
        .bind(only.unwrap_or(""))
        .fetch_all(app.db.pool())
        .await?;
    rows.iter()
        .map(|r| {
            let k: String = r.try_get("k")?;
            let mut l: String = r.try_get("l")?;
            if by == "day" {
                let ms: i64 = l.parse().unwrap_or(0);
                l = chrono::DateTime::from_timestamp_millis(ms)
                    .map_or_else(String::new, |t| t.format("%Y-%m-%d").to_string());
            }
            Ok(Row2 {
                key: k,
                label: l,
                requests: r.try_get("n")?,
                input_tokens: r.try_get("i")?,
                output_tokens: r.try_get("o")?,
                cost_microusd: r.try_get("c")?,
            })
        })
        .collect()
}

/// The newest calls, for the list of traces.
///
/// # Errors
/// A database failure.
pub async fn recent(
    app: &App,
    ws: &str,
    endpoint: Option<&str>,
    person: Option<&str>,
    limit: i64,
) -> Result<Vec<Call>> {
    let rows = sqlx::query(
        "SELECT trace_id, person, endpoint_id, endpoint, at_ms, input_tokens, output_tokens, cost_microusd, latency_ms, status FROM gateway_calls \
         WHERE workspace_id = $1 AND ($2 = '' OR endpoint = $2) AND ($3 = '' OR person = $3) ORDER BY at_ms DESC LIMIT $4",
    )
    .bind(ws)
    .bind(endpoint.unwrap_or(""))
    .bind(person.unwrap_or(""))
    .bind(limit)
    .fetch_all(app.db.pool())
    .await?;
    rows.iter()
        .map(|r| {
            Ok(Call {
                trace_id: r.try_get("trace_id")?,
                person: r.try_get("person")?,
                endpoint_id: r.try_get("endpoint_id")?,
                endpoint: r.try_get("endpoint")?,
                at_ms: r.try_get("at_ms")?,
                input_tokens: r.try_get("input_tokens")?,
                output_tokens: r.try_get("output_tokens")?,
                cost_microusd: r.try_get("cost_microusd")?,
                latency_ms: r.try_get("latency_ms")?,
                status: r.try_get("status")?,
            })
        })
        .collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn known_models_have_a_price_and_unknown_ones_none() {
        // 1,000 input and 500 output tokens of gpt-4o-mini: 150 + 300 millionths of a dollar.
        assert_eq!(cost_microusd("gpt-4o-mini", 1000, 500), 450);
        assert_eq!(
            cost_microusd("openai/GPT-4o-mini-2024", 1000, 500),
            450,
            "the longer name matches before gpt-4o"
        );
        assert_eq!(cost_microusd("gpt-4o", 1_000_000, 0), 2_500_000);
        assert_eq!(cost_microusd("llama-3-local", 1000, 1000), 0);
    }

    #[test]
    fn a_trace_becomes_a_call_and_one_without_a_person_is_not_ours() {
        let trace = json!({
            "trace_id": "tr-1", "request_time": "2026-11-15T14:52:18.553Z", "execution_duration": "7.242s", "state": "OK",
            "trace_metadata": {"mlflow.auth.username": "ana", "mlflow.gateway.endpointId": "e-1", "mlflow.trace.tokenUsage": "{\"input_tokens\": 10, \"output_tokens\": 5, \"total_tokens\": 15}"}
        });
        let call = parse_trace(&trace, "e-x", "chat", "gpt-4o-mini").unwrap();
        assert_eq!(
            (
                call.person.as_str(),
                call.endpoint_id.as_str(),
                call.input_tokens,
                call.output_tokens
            ),
            ("ana", "e-1", 10, 5)
        );
        assert_eq!((call.latency_ms, call.status.as_str()), (7242, "ok"));
        assert_eq!(call.at_ms, 1_794_754_338_553);
        let mut anonymous = trace.clone();
        anonymous["trace_metadata"]["mlflow.auth.username"] = json!("");
        assert!(parse_trace(&anonymous, "e-x", "chat", "m").is_none());
        let mut failed = trace;
        failed["state"] = json!("ERROR");
        assert_eq!(
            parse_trace(&failed, "e", "chat", "m").unwrap().status,
            "error"
        );
    }
}
