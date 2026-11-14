//! Traces by OpenTelemetry (proposal 0008): `POST …/mlflow/v1/traces`, which is what `OTEL_EXPORTER_OTLP_ENDPOINT` points a program at.
//!
//! The same rules as a trace logged by the `MLflow` client apply, and they are applied to the spans themselves before `MLflow` sees them:
//! the caller must be able to write to the experiment named by `x-mlflow-experiment-id`; one credential anywhere refuses the whole
//! request; the content of spans is replaced by a note unless the experiment keeps it; and each trace is private to the person who first
//! sent spans for it. Only protobuf is taken (what every exporter can send), and only uncompressed, so what is checked is what is kept.

use axum::{
    body::{Body, to_bytes},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use opentelemetry_proto::tonic::{
    collector::trace::v1::{ExportTraceServiceRequest, ExportTraceServiceResponse},
    common::v1::{AnyValue, KeyValue, any_value::Value as Any},
};
use prost::Message;

use super::{
    guard,
    service::{experiment_for, missing, send_bytes},
    store, traces,
};
use crate::{
    governance::context::WsCtx,
    kernel::{
        authz::Privilege,
        error::{Error, Result},
        state::App,
    },
};

/// The most a request may be, and the most it may hold.
const MAX_BYTES: usize = 4 * 1024 * 1024;
const MAX_SPANS: usize = 10_000;
const MAX_TRACES: usize = 200;

const PROTOBUF: &str = "application/x-protobuf";

fn refused(r: &guard::Refused) -> Error {
    Error::Invalid(r.0.into())
}

fn note() -> AnyValue {
    AnyValue {
        value: Some(Any::StringValue(guard::NOT_KEPT.to_owned())),
    }
}

/// Whether a value holds anything (an empty credential field is not a credential).
fn holds_something(v: Option<&AnyValue>) -> bool {
    match v.and_then(|v| v.value.as_ref()) {
        None => false,
        Some(Any::StringValue(s)) => !s.is_empty(),
        Some(Any::BytesValue(b)) => !b.is_empty(),
        Some(_) => true,
    }
}

fn clean_value(v: &AnyValue, depth: usize) -> std::result::Result<(), guard::Refused> {
    if depth > guard::DEPTH {
        return Err(guard::Refused("a trace is nested too deeply"));
    }
    match &v.value {
        Some(Any::StringValue(s)) => guard::text(s),
        Some(Any::BytesValue(b)) => guard::text(&String::from_utf8_lossy(b)),
        Some(Any::ArrayValue(a)) => a.values.iter().try_for_each(|i| clean_value(i, depth + 1)),
        Some(Any::KvlistValue(l)) => l.values.iter().try_for_each(|kv| {
            if guard::secret_key(&kv.key) && holds_something(kv.value.as_ref()) {
                return Err(guard::Refused("a credential is in the trace"));
            }
            guard::text(&kv.key)?;
            kv.value
                .as_ref()
                .map_or(Ok(()), |v| clean_value(v, depth + 1))
        }),
        _ => Ok(()),
    }
}

fn clean_attrs(attrs: &mut [KeyValue], keep: bool) -> std::result::Result<(), guard::Refused> {
    for kv in attrs {
        if guard::secret_key(&kv.key) && holds_something(kv.value.as_ref()) {
            return Err(guard::Refused("a credential is in the trace"));
        }
        guard::text(&kv.key)?;
        if !keep && guard::content_key(&kv.key) {
            kv.value = Some(note());
        } else if let Some(v) = &kv.value {
            clean_value(v, 0)?;
        }
    }
    Ok(())
}

/// Checks and cleans every string a request carries; returns the traces it names.
fn clean(req: &mut ExportTraceServiceRequest, keep: bool) -> Result<Vec<String>> {
    let mut traces: Vec<String> = Vec::new();
    let mut spans = 0_usize;
    for rs in &mut req.resource_spans {
        if let Some(r) = rs.resource.as_mut() {
            clean_attrs(&mut r.attributes, keep).map_err(|r| refused(&r))?;
        }
        for ss in &mut rs.scope_spans {
            if let Some(s) = ss.scope.as_mut() {
                guard::text(&s.name).map_err(|r| refused(&r))?;
                clean_attrs(&mut s.attributes, keep).map_err(|r| refused(&r))?;
            }
            for span in &mut ss.spans {
                spans += 1;
                if spans > MAX_SPANS {
                    return Err(Error::Invalid(format!("send at most {MAX_SPANS} spans")));
                }
                if span.trace_id.len() != 16 || span.trace_id.iter().all(|b| *b == 0) {
                    return Err(Error::Invalid("a span names its trace".into()));
                }
                let id = format!("tr-{}", hex(&span.trace_id));
                if !traces.contains(&id) {
                    if traces.len() == MAX_TRACES {
                        return Err(Error::Invalid(format!("send at most {MAX_TRACES} traces")));
                    }
                    traces.push(id);
                }
                guard::text(&span.name).map_err(|r| refused(&r))?;
                clean_attrs(&mut span.attributes, keep).map_err(|r| refused(&r))?;
                for e in &mut span.events {
                    guard::text(&e.name).map_err(|r| refused(&r))?;
                    clean_attrs(&mut e.attributes, keep).map_err(|r| refused(&r))?;
                }
                for l in &mut span.links {
                    clean_attrs(&mut l.attributes, keep).map_err(|r| refused(&r))?;
                }
                if let Some(s) = &span.status {
                    guard::text(&s.message).map_err(|r| refused(&r))?;
                }
            }
        }
    }
    Ok(traces)
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    bytes.iter().fold(String::new(), |mut out, b| {
        let _ = write!(out, "{b:02x}");
        out
    })
}

/// Takes one export request.
///
/// # Errors
/// Not allowed (or not there: the same answer), not valid, or `MLflow` could not take it.
pub(super) async fn ingest(app: &App, ctx: &WsCtx, headers: &HeaderMap, body: Body) -> Result<()> {
    let kind = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(|v| {
            v.split(';')
                .next()
                .unwrap_or("")
                .trim()
                .to_ascii_lowercase()
        });
    if kind.as_deref() != Some(PROTOBUF) {
        return Err(Error::Invalid(format!("send spans as {PROTOBUF}")));
    }
    if headers
        .get(header::CONTENT_ENCODING)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| !v.eq_ignore_ascii_case("identity"))
    {
        return Err(Error::Invalid(
            "send spans without compression (what is checked is what is kept)".into(),
        ));
    }
    let experiment = headers
        .get("x-mlflow-experiment-id")
        .and_then(|v| v.to_str().ok())
        .filter(|v| !v.is_empty())
        .ok_or_else(|| Error::Invalid("name the experiment in x-mlflow-experiment-id".into()))?;
    let sec = experiment_for(app, ctx, experiment, Privilege::Modify).await?;
    let bytes = to_bytes(body, MAX_BYTES)
        .await
        .map_err(|_| Error::Invalid("the request is too large".into()))?;
    let mut req = ExportTraceServiceRequest::decode(bytes)
        .map_err(|_| Error::Invalid("the body is not an OTLP trace export".into()))?;
    let keep = traces::keeps_content(app, experiment).await?;
    let ids = clean(&mut req, keep)?;
    if ids.is_empty() {
        return Ok(());
    }
    // Each trace is its first sender's: another person's spans cannot be added to it, and one trace is in one experiment.
    for id in &ids {
        let fresh = store::insert_new(
            app.db.pool(),
            &ctx.workspace.id,
            "trace",
            id,
            &sec.id,
            &ctx.identity.subject,
        )
        .await?;
        if !fresh {
            let by = store::created_by(app.db.pool(), &ctx.workspace.id, "trace", id).await?;
            let at = store::securable_of(app.db.pool(), &ctx.workspace.id, "trace", id).await?;
            if by.as_deref() != Some(ctx.identity.subject.as_str())
                || at.as_deref() != Some(&sec.id)
            {
                return Err(missing());
            }
        }
    }
    send_bytes(
        app,
        "v1/traces",
        &[
            ("content-type", PROTOBUF),
            ("x-mlflow-experiment-id", experiment),
        ],
        req.encode_to_vec(),
    )
    .await
}

/// What an exporter expects back: an empty export response.
pub(super) fn answer() -> Response {
    let mut res = (
        StatusCode::OK,
        ExportTraceServiceResponse::default().encode_to_vec(),
    )
        .into_response();
    res.headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static(PROTOBUF));
    res
}
