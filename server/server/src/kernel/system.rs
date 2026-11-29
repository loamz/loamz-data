//! The routes that belong to no feature: health and readiness.

use axum::{
    Json,
    body::Bytes,
    extract::State,
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use utoipa::{OpenApi, ToSchema};

use super::{
    auth::AUDIENCE,
    error::{Error, Result},
    http::{Routes, json as body_json},
    openapi::Problem,
    state::Shared,
};

#[derive(Serialize, ToSchema)]
struct Health {
    status: &'static str,
}

/// The identity provider's `OpenID Connect` token answer.
#[derive(ToSchema)]
#[allow(dead_code)]
struct TokenAnswer {
    access_token: String,
    token_type: String,
    expires_in: i64,
    refresh_token: Option<String>,
    refresh_expires_in: Option<i64>,
    id_token: Option<String>,
    scope: Option<String>,
    #[serde(flatten)]
    extra: std::collections::BTreeMap<String, Value>,
}

#[utoipa::path(
    get, path = "/healthz", operation_id = "system_healthz", tag = "system", security(()),
    summary = "The process is up.",
    responses((status = 200, description = "OK", body = Health))
)]
async fn healthz() -> Json<Health> {
    Json(Health { status: "ok" })
}

/// Ready means the database answers.
#[utoipa::path(
    get, path = "/readyz", operation_id = "system_readyz", tag = "system", security(()),
    summary = "The database answers.",
    responses((status = 200, description = "OK", body = Health), (status = 500, description = "The request did not complete.", body = Problem, content_type = "application/problem+json"))
)]
async fn readyz(State(app): State<Shared>) -> Result<Json<Health>> {
    sqlx::query("SELECT 1")
        .execute(app.db.pool())
        .await
        .map_err(|e| Error::Internal(format!("not ready: {e}")))?;
    Ok(Json(Health { status: "ready" }))
}

/// What a page may ask the sign-in service for through us. Nothing else is accepted, and the client is always ours.
#[derive(Deserialize, ToSchema)]
struct TokenRequest {
    grant_type: String,
    #[serde(default)]
    code: String,
    #[serde(default)]
    redirect_uri: String,
    #[serde(default)]
    code_verifier: String,
    #[serde(default)]
    #[schema(write_only)]
    refresh_token: String,
}

fn need(field: &str, name: &str) -> Result<()> {
    if field.is_empty() {
        Err(Error::Invalid(format!("{name} is required")))
    } else {
        Ok(())
    }
}

/// The sign-in token exchange, done by the server for the browser.
///
/// Every workspace is a website of its own, and the identity provider only lets exact addresses call its token endpoint from a
/// page. Rather than open it to every address, the page asks its own server, which asks the identity provider directly. Only two
/// requests pass (exchange a code, renew a session), always as the `loamz-data` client; nothing is stored or logged.
#[utoipa::path(
    post, path = "/api/v1/auth/token", operation_id = "system_token", tag = "system", request_body = TokenRequest, security(()),
    summary = "The sign-in token exchange, done by the server for the browser.",
    description = "Every workspace is its own website, and the identity provider only lets exact addresses call its token endpoint from a page. The page asks its own server, which asks the identity provider directly. Only `authorization_code` (with `code`, `redirect_uri`, `code_verifier`) and `refresh_token` pass, always as the `loamz-data` client. Needs no token: it is how a page gets one.",
    responses((status = 200, description = "The identity provider's token answer", body = TokenAnswer), (status = 400, description = "The request is not valid.", body = Problem, content_type = "application/problem+json"), (status = 502, description = "The request did not complete.", body = Problem, content_type = "application/problem+json"), (status = 503, description = "The service is not available.", body = Problem, content_type = "application/problem+json"))
)]
async fn token(State(app): State<Shared>, body: Bytes) -> Result<Response> {
    let r: TokenRequest = body_json(&body)?;
    if [&r.code, &r.redirect_uri, &r.code_verifier, &r.refresh_token]
        .iter()
        .any(|f| f.len() > 4096)
    {
        return Err(Error::Invalid("the request is too large".into()));
    }
    let form: Vec<(&str, &str)> = match r.grant_type.as_str() {
        "authorization_code" => {
            need(&r.code, "code")?;
            need(&r.redirect_uri, "redirect_uri")?;
            need(&r.code_verifier, "code_verifier")?;
            vec![
                ("grant_type", "authorization_code"),
                ("client_id", AUDIENCE),
                ("code", &r.code),
                ("redirect_uri", &r.redirect_uri),
                ("code_verifier", &r.code_verifier),
            ]
        }
        "refresh_token" => {
            need(&r.refresh_token, "refresh_token")?;
            vec![
                ("grant_type", "refresh_token"),
                ("client_id", AUDIENCE),
                ("refresh_token", &r.refresh_token),
            ]
        }
        _ => {
            return Err(Error::Invalid(
                "grant_type must be authorization_code or refresh_token".into(),
            ));
        }
    };
    let (status, text) = app.verifier.exchange(&form).await.map_err(|e| {
        tracing::warn!(
            error = e,
            "the sign-in service did not answer a token request"
        );
        Error::Unavailable("the sign-in service did not answer".into())
    })?;
    // The identity provider's own answer, success or refusal; any other status is not something to pass on.
    let code = match status {
        200 | 400 | 401 => StatusCode::from_u16(status).unwrap_or(StatusCode::BAD_GATEWAY),
        _ => StatusCode::BAD_GATEWAY,
    };
    Ok((
        code,
        [
            (header::CONTENT_TYPE, "application/json"),
            (header::CACHE_CONTROL, "no-store"),
        ],
        text,
    )
        .into_response())
}

#[must_use]
pub fn routes() -> Routes {
    Routes::new()
        .get("/healthz", healthz)
        .get("/readyz", readyz)
        .post("/api/v1/auth/token", token)
}

/// This area's part of the `OpenAPI` document.
#[derive(OpenApi)]
#[openapi(paths(healthz, readyz, token), components(schemas(Problem)))]
pub struct Doc;
