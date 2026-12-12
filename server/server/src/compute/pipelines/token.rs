//! The short tokens this server gives Airflow's API when it asks about pipelines (proposal 0014): the person's own, from what the catalog lets
//! them see, run and change now, signed with the key Airflow's access manager (`deploy/airflow/loamz_airflow`) verifies with, and a system one
//! for erasing a pipeline's history. Airflow's own pages are not shown in the console: our pages show what it knows.

use std::{
    collections::HashMap,
    sync::{Mutex, OnceLock},
};

use jsonwebtoken::{Algorithm, EncodingKey, Header};
use serde::Serialize;

use super::service;
use crate::{
    governance::context::WsCtx,
    kernel::{
        error::{Error, Result},
        now_ms,
        state::Shared,
    },
};

/// How long a token Airflow is given is good for, and how long one is kept before the grants are read again.
const TOKEN_SECONDS: i64 = 300;
const KEEP_MS: i64 = 60_000;

#[derive(Serialize)]
struct Claims<'a> {
    sub: &'a str,
    name: &'a str,
    teams: [&'a str; 0],
    see: &'a [String],
    run: &'a [String],
    edit: &'a [String],
    aud: &'static str,
    iat: i64,
    nbf: i64,
    exp: i64,
}

/// A token for the person, from what the catalog lets them do with each pipeline now. Kept for a minute so a page that asks for dozens of
/// things reads the grants once.
pub(crate) async fn token_for(app: &Shared, ctx: &WsCtx) -> Result<String> {
    static KEPT: OnceLock<Mutex<HashMap<String, (i64, String)>>> = OnceLock::new();
    let key = app
        .airflow_key
        .as_deref()
        .ok_or_else(|| Error::Unavailable("pipelines are not set up on this server".into()))?;
    let id = format!("{}:{}", ctx.workspace.id, ctx.identity.subject);
    let kept = KEPT.get_or_init(Mutex::default);
    let now = now_ms();
    if let Some((until, token)) = kept
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .get(&id)
        && *until > now
    {
        return Ok(token.clone());
    }
    let access = service::access(app, ctx).await?;
    let seconds = now / 1000;
    let token = jsonwebtoken::encode(
        &Header::new(Algorithm::HS512),
        &Claims {
            sub: &ctx.identity.subject,
            name: &ctx.identity.name,
            teams: [],
            see: &access.see,
            run: &access.run,
            edit: &access.edit,
            aud: "apache-airflow",
            iat: seconds,
            nbf: seconds - 5,
            exp: seconds + TOKEN_SECONDS,
        },
        &EncodingKey::from_secret(key.as_bytes())
            .map_err(|_| Error::Internal("the key for Airflow cannot be used".into()))?,
    )
    .map_err(|_| Error::Internal("a token for Airflow could not be made".into()))?;
    kept.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .insert(id, (now + KEEP_MS, token.clone()));
    Ok(token)
}

/// Mints a short token for Airflow with system identity and edit rights on a specific DAG, for deletion/erasure.
pub(crate) fn system_token(app: &crate::kernel::state::App, dag: &str) -> Result<String> {
    let key = app
        .airflow_key
        .as_deref()
        .ok_or_else(|| Error::Unavailable("pipelines are not set up on this server".into()))?;
    let now = now_ms() / 1000;
    let dags = [dag.to_owned()];
    jsonwebtoken::encode(
        &Header::new(Algorithm::HS512),
        &Claims {
            sub: "system",
            name: "system",
            teams: [],
            see: &dags,
            run: &dags,
            edit: &dags,
            aud: "apache-airflow",
            iat: now,
            nbf: now - 5,
            exp: now + TOKEN_SECONDS,
        },
        &EncodingKey::from_secret(key.as_bytes())
            .map_err(|_| Error::Internal("the key for Airflow cannot be used".into()))?,
    )
    .map_err(|_| Error::Internal("a token for Airflow could not be made".into()))
}
