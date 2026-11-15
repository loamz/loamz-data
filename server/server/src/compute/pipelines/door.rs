//! Airflow's own pages inside the console, at `/airflow-ui/` on `a-<workspace id>.<base>` (proposal 0014), the way `MLflow`'s are (0011, 0013).
//!
//! The browser holds the cookie `loamz_af` (`HttpOnly`, Secure, path `/airflow-ui/`) that a one-time ticket became on this address; every
//! request here is checked against it, and answered by Airflow only after this door put the person's short token on it: their pipelines (as the
//! catalog says they may see, run and change them), signed with the key Airflow verifies with. Airflow's own access manager
//! (`deploy/airflow/loamz_airflow`) believes nothing else. Only the pages, their files and the two API prefixes the pages use are passed; the
//! API's own documents, its worker interface and its administrative routes are not.

use std::{
    collections::HashMap,
    sync::{Mutex, OnceLock},
    time::Duration,
};

use axum::{
    body::Bytes,
    extract::{Path, RawQuery, State},
    http::{HeaderMap, HeaderValue, Method, StatusCode, header},
    response::{IntoResponse, Response},
};
use jsonwebtoken::{Algorithm, EncodingKey, Header};
use serde::Serialize;
use serde_json::json;

use super::service;
use crate::{
    governance::{context::WsCtx, workspaces::ui_session},
    kernel::{
        auth::Identity,
        error::{Error, Result},
        http::Routes,
        now_ms,
        state::Shared,
    },
};

/// The cookie the browser sends to `/airflow-ui/`.
pub const COOKIE: &str = "loamz_af";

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
async fn token_for(app: &Shared, ctx: &WsCtx) -> Result<String> {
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
        &EncodingKey::from_secret(key.as_bytes()),
    )
    .map_err(|_| Error::Internal("a token for Airflow could not be made".into()))?;
    kept.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .insert(id, (now + KEEP_MS, token.clone()));
    Ok(token)
}

fn host_of(headers: &HeaderMap) -> &str {
    headers
        .get("x-forwarded-host")
        .or_else(|| headers.get(header::HOST))
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
}

fn set_cookie(value: &str, max_age_s: i64, host: &str) -> String {
    let name = host
        .split(',')
        .next()
        .unwrap_or("")
        .trim()
        .split(':')
        .next()
        .unwrap_or("");
    // On `*.localhost` each name is a site of its own, so only `None` is sent in a frame (development only).
    let same_site = if name.ends_with(".localhost") {
        "None"
    } else {
        "Strict"
    };
    format!(
        "{COOKIE}={value}; Max-Age={max_age_s}; Path=/airflow-ui/; HttpOnly; Secure; SameSite={same_site}"
    )
}

fn cookie_of(headers: &HeaderMap) -> Option<&str> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|pair| pair.trim().strip_prefix(COOKIE)?.strip_prefix('='))
        .find(|v| !v.is_empty())
}

async fn who(app: &Shared, headers: &HeaderMap) -> Result<Identity> {
    let cookie = cookie_of(headers).ok_or(Error::Unauthorized)?;
    ui_session::identity_of(app, cookie, host_of(headers)).await
}

async fn open(State(app): State<Shared>, c: WsCtx) -> Result<Response> {
    if app.airflow_key.is_none() {
        return Err(Error::Unavailable(
            "pipelines are not set up on this server".into(),
        ));
    }
    ui_session::ensure_person(&c)?;
    let opened = ui_session::open_ticket(&app, &c.identity, &c.workspace.id).await?;
    let mut response = axum::Json(json!({"ticket": opened.ticket, "expires_ms": opened.expires_ms, "url": "/airflow-ui/exchange"})).into_response();
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(response)
}

async fn close(State(app): State<Shared>, c: WsCtx) -> Result<StatusCode> {
    ui_session::close_session(&app, &c.identity, &c.workspace.id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(serde::Deserialize)]
struct Exchange {
    ticket: String,
    dark: Option<String>,
    quiet: Option<String>,
    /// Where in Airflow to go on to (a path below `/airflow-ui/`, with its query), so a shared link or a reload comes back to the same place.
    to: Option<String>,
}

async fn exchange(
    State(app): State<Shared>,
    headers: HeaderMap,
    axum::extract::Query(q): axum::extract::Query<Exchange>,
) -> Result<Response> {
    let host = host_of(&headers);
    let opened = ui_session::redeem(&app, &q.ticket, host).await?;
    let seconds = ((opened.expires_ms - now_ms()) / 1000).max(0);
    let mut response = if q.quiet.is_some() {
        StatusCode::NO_CONTENT.into_response()
    } else {
        let (place, query) =
            q.to.as_deref()
                .unwrap_or("")
                .split_once('?')
                .unwrap_or((q.to.as_deref().unwrap_or(""), ""));
        let place =
            if passed(place, &Method::GET) && !place.starts_with('/') && !place.contains("//") {
                place
            } else {
                ""
            };
        let query: String = query
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || "=&_-.,:%".contains(*c))
            .collect();
        let dark = match q.dark.as_deref() {
            Some("true") => "dark=true",
            Some("false") => "dark=false",
            _ => "",
        };
        let joined = [query.as_str(), dark]
            .iter()
            .filter(|p| !p.is_empty())
            .copied()
            .collect::<Vec<_>>()
            .join("&");
        axum::response::Redirect::to(&format!(
            "/airflow-ui/{place}{}{joined}",
            if joined.is_empty() { "" } else { "?" }
        ))
        .into_response()
    };
    response.headers_mut().insert(
        header::SET_COOKIE,
        HeaderValue::from_str(&set_cookie(&opened.cookie, seconds, host))
            .map_err(|_| Error::Internal("the cookie is not a header".into()))?,
    );
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(response)
}

/// What a framed page may do: be shown by the console's own site for this workspace and nobody else's, never be kept.
fn frame_headers(response: &mut Response, headers: &HeaderMap) {
    let host = headers
        .get("x-forwarded-host")
        .or_else(|| headers.get(header::HOST))
        .and_then(|v| v.to_str().ok())
        .and_then(|h| h.split(',').next())
        .map(str::trim)
        .filter(|h| {
            h.starts_with("a-")
                && h.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-.:".contains(&b))
        })
        .map(|h| format!("w-{}", &h[2..]));
    let policy = format!(
        "frame-ancestors {}; base-uri 'self'; object-src 'none'",
        host.as_deref().unwrap_or("'none'")
    );
    let h = response.headers_mut();
    h.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_str(&policy)
            .unwrap_or_else(|_| HeaderValue::from_static("frame-ancestors 'none'")),
    );
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    h.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("same-origin"),
    );
}

/// Airflow's pages and files, and the API prefixes they call. Its documents, worker interface, sign-in and administrative routes are not here.
fn passed(path: &str, method: &Method) -> bool {
    if path.is_empty() {
        return method == Method::GET;
    }
    if path
        .split('/')
        .any(|p| p == ".." || p == "." || p.contains('\\'))
        || path.len() > 512
    {
        return false;
    }
    let administrative = [
        "connections",
        "variables",
        "pools",
        "config",
        "configs",
        "plugins",
        "providers",
        "importErrors",
        "dagSources",
        "parseDagFile",
        "dagWarnings",
    ];
    let first = path.split('/').next().unwrap_or("");
    let second = path.split('/').nth(1).unwrap_or("");
    match first {
        "api" => path.starts_with("api/v2/") && !administrative.contains(&second),
        // The page's own data. Its configuration is public settings (the auth manager answers for the rest); connections are not for anyone.
        "ui" => !matches!(
            second,
            "connections" | "variables" | "pools" | "plugins" | "providers"
        ),
        "static" => method == Method::GET,
        "docs" | "redoc" | "openapi.json" | "execution" | "auth" | "public" | "monitor" => false,
        // Any other path is one of the page's own screens (the page answers them all): reading only, and not the administrative ones.
        _ => method == Method::GET && !administrative.contains(&first),
    }
}

fn http() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .timeout(Duration::from_mins(1))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap_or_default()
    })
}

/// The few things Airflow's page needs told, put at the top of its page: start in the console's light or dark, say where in it the person is
/// (its router moves with `pushState`), follow the console's theme, and renew the session with a fresh ticket. Speaks only to the console's site.
const BRIDGE: &str = r"<script>(function(){var key='chakra-ui-color-mode';try{var q=new URLSearchParams(location.search);if(q.has('dark')){localStorage.setItem(key,q.get('dark')==='true'?'dark':'light');q.delete('dark');history.replaceState(null,'',location.pathname+(q.toString()?'?'+q.toString():'')+location.hash)}}catch(e){}var parentOrigin=location.protocol+'//w-'+location.host.slice(2);function say(){try{parent.postMessage({loamz:'airflow-place',path:location.pathname+location.search},parentOrigin)}catch(e){}}['pushState','replaceState'].forEach(function(n){var o=history[n];history[n]=function(){var r=o.apply(this,arguments);say();return r}});addEventListener('popstate',say);addEventListener('load',say);addEventListener('message',function(e){if(e.origin!==parentOrigin||!e.data)return;if(e.data.loamz==='airflow-theme'){try{localStorage.setItem(key,e.data.dark?'dark':'light')}catch(x){}location.reload()}if(e.data.loamz==='airflow-ticket'&&typeof e.data.ticket==='string'){fetch('/airflow-ui/exchange?quiet=1&ticket='+encodeURIComponent(e.data.ticket),{credentials:'same-origin'})}})})();</script>";

/// Parts of Airflow's page that are not a person's to use here: its administrative menu, its documents, and its own account menu (the console
/// shows who is signed in).
const HIDE: &str = "<style>[data-testid=\"nav-assets-link\"],button[aria-label=\"Browse\"],button[aria-label=\"Docs\"],button[aria-label=\"User\"]{display:none!important}</style>";

async fn through(
    app: &Shared,
    headers: &HeaderMap,
    method: Method,
    path: &str,
    query: Option<String>,
    body: Bytes,
) -> Result<Response> {
    let identity = who(app, headers).await?;
    if !passed(path, &method) {
        return Err(Error::NotFound("not found".into()));
    }
    let base = app
        .airflow_url
        .as_deref()
        .ok_or_else(|| Error::Unavailable("pipelines are not set up on this server".into()))?;
    let workspace = identity.confined_to.clone().ok_or(Error::Unauthorized)?;
    let ctx = WsCtx::open(app, identity, &workspace).await?;
    let token = token_for(app, &ctx).await?;
    let url = format!(
        "{}/airflow-ui/{path}{}",
        base.trim_end_matches('/'),
        query.map(|q| format!("?{q}")).unwrap_or_default()
    );
    let mut request = http().request(method, url).bearer_auth(token);
    for name in [
        header::CONTENT_TYPE,
        header::ACCEPT,
        header::IF_NONE_MATCH,
        header::IF_MODIFIED_SINCE,
    ] {
        if let Some(value) = headers.get(&name) {
            request = request.header(name, value);
        }
    }
    let reply = request.body(body).send().await.map_err(|e| {
        tracing::warn!(error = %e, "Airflow did not answer");
        Error::Unavailable("Airflow did not answer".into())
    })?;
    let status = StatusCode::from_u16(reply.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
    let kept: Vec<(header::HeaderName, HeaderValue)> = [
        header::CONTENT_TYPE,
        header::ETAG,
        header::LAST_MODIFIED,
        header::CONTENT_DISPOSITION,
    ]
    .into_iter()
    .filter_map(|name| {
        reply
            .headers()
            .get(&name)
            .and_then(|v| HeaderValue::from_bytes(v.as_bytes()).ok())
            .map(|v| (name, v))
    })
    .collect();
    let html = kept.iter().any(|(n, v)| {
        n == header::CONTENT_TYPE && v.to_str().is_ok_and(|v| v.starts_with("text/html"))
    });
    let bytes = reply
        .bytes()
        .await
        .map_err(|_| Error::Unavailable("Airflow did not answer".into()))?;
    let mut response = if html {
        let page = String::from_utf8_lossy(&bytes).replacen(
            "</head>",
            &format!("{BRIDGE}{HIDE}</head>"),
            1,
        );
        (status, page).into_response()
    } else {
        (status, bytes).into_response()
    };
    for (name, value) in kept {
        response.headers_mut().insert(name, value);
    }
    let cache = if path.starts_with("static/") {
        "private, max-age=3600"
    } else {
        "no-store"
    };
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static(cache));
    frame_headers(&mut response, headers);
    Ok(response)
}

macro_rules! door {
    ($method:expr) => {
        |State(app): State<Shared>,
         headers: HeaderMap,
         Path(path): Path<String>,
         RawQuery(q): RawQuery,
         body: Bytes| async move { through(&app, &headers, $method, &path, q, body).await }
    };
}

/// The routes of the door.
#[must_use]
pub fn routes() -> Routes {
    Routes::new()
        .post("/api/v1/workspaces/{ws}/airflow-ui/session", open)
        .delete("/api/v1/workspaces/{ws}/airflow-ui/session", close)
        .get("/airflow-ui/exchange", exchange)
        .get(
            "/airflow-ui/",
            |State(app): State<Shared>, headers: HeaderMap, RawQuery(q): RawQuery| async move {
                through(&app, &headers, Method::GET, "", q, Bytes::new()).await
            },
        )
        .get("/airflow-ui/{*path}", door!(Method::GET))
        .post("/airflow-ui/{*path}", door!(Method::POST))
        .put("/airflow-ui/{*path}", door!(Method::PUT))
        .patch("/airflow-ui/{*path}", door!(Method::PATCH))
        .delete("/airflow-ui/{*path}", door!(Method::DELETE))
}
