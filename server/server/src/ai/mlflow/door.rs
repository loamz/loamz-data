//! The door in front of `MLflow`'s own screens, framed in the console at `/mlflow-ui/` (proposal 0011). The browser holds the cookie
//! `loamz_ml` (`HttpOnly`, Secure, `SameSite=Strict`, path `/mlflow-ui/`) that `POST /api/v1/workspaces/{ws}/mlflow-ui/session` set; every
//! request here is checked against it, on the workspace's own site, and answers as that person. The page's shell and its static files come
//! from `MLflow` and hold no tenant data; every other call the UI makes is refused until it has its own check (stage 3).

use axum::{
    body::{Body, Bytes},
    extract::{Path, RawQuery, State},
    http::{HeaderMap, HeaderName, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde_json::json;

use super::{service::fetch_raw, ui};
use crate::{
    governance::{context::WsCtx, workspaces::ui_session},
    kernel::{
        auth::Identity,
        error::{Error, Result},
        http::Routes,
        state::Shared,
    },
};

/// The cookie the browser sends to `/mlflow-ui/`.
pub const COOKIE: &str = "loamz_ml";

/// The links of `MLflow`'s sidebar that lead to what we do not govern yet (its gateway, settings and docs, and the evaluation and dashboard
/// features that answer empty). Hidden by a style added to its page, which changes nothing else; as each is governed, its line goes.
const NOT_YET: [&str; 10] = [
    "#/gateway",
    "#/settings",
    "mlflow.org",
    "/issues",
    "/dashboard",
    "/chat-sessions",
    "/judges",
    "/review-queue",
    "/datasets",
    "/playground",
];

/// Parts of its page that are the console's business: which workspace this is (a site of its own) and who is signed in (its sidebar would show
/// the person's id; the console's corner shows their name).
const NOT_THEIRS: [&str; 3] = [
    "[data-component-id=\"workspace_selector\"]",
    "aside button[role=\"combobox\"]",
    "aside button[aria-haspopup=\"menu\"]",
];

fn hide_ungoverned() -> String {
    let links = NOT_YET
        .iter()
        .map(|part| format!("aside a[href*=\"{part}\"]{{display:none!important}}"));
    let parts = NOT_THEIRS
        .iter()
        .map(|selector| format!("{selector}{{display:none!important}}"));
    format!("<style>{}</style>", links.chain(parts).collect::<String>())
}

fn set_cookie(value: &str, max_age_s: i64) -> String {
    format!(
        "{COOKIE}={value}; Max-Age={max_age_s}; Path=/mlflow-ui/; HttpOnly; Secure; SameSite=Strict"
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

/// Brings `MLflow`'s roles for the caller in step with what the catalog says they may do (native mode; nothing to do otherwise).
async fn sync(State(app): State<Shared>, c: WsCtx) -> Result<StatusCode> {
    ui_session::ensure_person(&c)?;
    super::native::sync_person(&app, &c).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn open(State(app): State<Shared>, c: WsCtx) -> Result<Response> {
    let opened = ui_session::open_session(&app, &c.identity, &c.workspace.id).await?;
    super::native::sync_person(&app, &c).await?;
    let seconds = ((opened.expires_ms - crate::kernel::now_ms()) / 1000).max(0);
    let mut response =
        axum::Json(json!({"expires_ms": opened.expires_ms, "url": "/mlflow-ui/"})).into_response();
    response.headers_mut().insert(
        header::SET_COOKIE,
        HeaderValue::from_str(&set_cookie(&opened.cookie, seconds))
            .map_err(|_| Error::Internal("the cookie is not a header".into()))?,
    );
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(response)
}

async fn close(State(app): State<Shared>, c: WsCtx) -> Result<Response> {
    ui_session::close_session(&app, &c.identity, &c.workspace.id).await?;
    let mut response = StatusCode::NO_CONTENT.into_response();
    response.headers_mut().insert(
        header::SET_COOKIE,
        HeaderValue::from_str(&set_cookie("", 0))
            .map_err(|_| Error::Internal("the cookie is not a header".into()))?,
    );
    Ok(response)
}

/// Who is asking: the person the cookie stands for, on the site it was sent to.
async fn who(app: &Shared, headers: &HeaderMap) -> Result<Identity> {
    let cookie = cookie_of(headers).ok_or(Error::Unauthorized)?;
    let host = headers
        .get("x-forwarded-host")
        .or_else(|| headers.get(header::HOST))
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    ui_session::identity_of(app, cookie, host).await
}

/// What a framed page may do: be shown by the console's own site and nobody else's, load nothing from elsewhere, never be kept.
fn frame_headers(response: &mut Response) {
    let h = response.headers_mut();
    h.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("frame-ancestors 'self'; base-uri 'self'; object-src 'none'"),
    );
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    h.insert(
        HeaderName::from_static("referrer-policy"),
        HeaderValue::from_static("same-origin"),
    );
}

/// `MLflow`'s own page, as it is: its sidebar is the console's second sidebar.
async fn shell(State(app): State<Shared>, headers: HeaderMap) -> Result<Response> {
    who(&app, &headers).await?;
    let (status, _, bytes) = fetch_raw(&app, "").await?;
    if status != 200 {
        return Err(Error::Unavailable("MLflow could not show its page".into()));
    }
    let page = String::from_utf8_lossy(&bytes).replacen(
        "</head>",
        &format!("{}</head>", hide_ungoverned()),
        1,
    );
    let mut response = (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
        page,
    )
        .into_response();
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    frame_headers(&mut response);
    Ok(response)
}

/// A file under `static-files/`: only plain names (no `..`, no backslash).
fn plain(path: &str) -> bool {
    !path.is_empty()
        && path.len() <= 256
        && !path.contains('\\')
        && path
            .split('/')
            .all(|p| !p.is_empty() && p != "." && p != "..")
}

/// The page's compiled files never change while `MLflow` is the same, and a page asks for dozens at once: keep what was fetched (up to
/// 64 MiB in all), and ask again once if `MLflow` drops one request.
async fn static_file(app: &Shared, path: &str) -> Result<(Option<String>, Vec<u8>)> {
    use std::{
        collections::HashMap,
        sync::{Mutex, OnceLock},
    };
    type Kept = Mutex<(HashMap<String, (Option<String>, Vec<u8>)>, usize)>;
    static KEPT: OnceLock<Kept> = OnceLock::new();
    const LIMIT: usize = 64 << 20;
    let kept = KEPT.get_or_init(Mutex::default);
    if let Some(hit) = kept
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .0
        .get(path)
    {
        return Ok(hit.clone());
    }
    let got = match fetch_raw(app, path).await {
        Ok(got) => got,
        Err(_) => fetch_raw(app, path).await?,
    };
    let (status, kind, bytes) = got;
    if status != 200 {
        return Err(Error::NotFound("not found".into()));
    }
    let mut guard = kept
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if guard.1 + bytes.len() <= LIMIT {
        guard.1 += bytes.len();
        guard
            .0
            .insert(path.to_owned(), (kind.clone(), bytes.clone()));
    }
    Ok((kind, bytes))
}

async fn below(
    State(app): State<Shared>,
    headers: HeaderMap,
    Path(path): Path<String>,
    RawQuery(query): RawQuery,
) -> Result<Response> {
    let identity = who(&app, &headers).await?;
    // Compiled pages, scripts, styles, fonts and icons: the same for everyone, so they are the one thing passed straight through.
    if let Some(file) = path.strip_prefix("static-files/").filter(|f| plain(f)) {
        let (kind, bytes) = static_file(&app, &format!("static-files/{file}")).await?;
        let mut response = Response::new(Body::from(bytes));
        if let Some(kind) = kind.and_then(|k| HeaderValue::from_str(&k).ok()) {
            response.headers_mut().insert(header::CONTENT_TYPE, kind);
        }
        response.headers_mut().insert(
            header::CACHE_CONTROL,
            HeaderValue::from_static("private, max-age=3600"),
        );
        frame_headers(&mut response);
        return Ok(response);
    }
    // Everything else the page asks for is one of the gateway's own operations, read-only, with its checks.
    let c = ws_of(&app, identity).await?;
    Ok(ui::serve(&app, &c, "GET", &path, query, &[]).await)
}

/// The page's calls that send something (searches, GraphQL, and in native mode its edits and deletes), with a body the size of any tracking call.
async fn with_body(
    method: &'static str,
    app: Shared,
    headers: HeaderMap,
    path: String,
    query: Option<String>,
    body: Bytes,
) -> Result<Response> {
    let identity = who(&app, &headers).await?;
    let c = ws_of(&app, identity).await?;
    Ok(ui::serve(&app, &c, method, &path, query, &body).await)
}

async fn ws_of(app: &Shared, identity: Identity) -> Result<WsCtx> {
    let ws = identity.confined_to.clone().ok_or(Error::Unauthorized)?;
    WsCtx::open(app, identity, &ws).await
}

/// The routes of the door.
#[must_use]
pub fn routes() -> Routes {
    Routes::new()
        .post("/api/v1/workspaces/{ws}/mlflow-ui/session", open)
        .delete("/api/v1/workspaces/{ws}/mlflow-ui/session", close)
        .get("/mlflow-ui/", shell)
        .get("/mlflow-ui/{*path}", below)
        .post(
            "/mlflow-ui/{*path}",
            |State(app): State<Shared>,
             headers: HeaderMap,
             Path(path): Path<String>,
             RawQuery(q): RawQuery,
             body: Bytes| async move {
                with_body("POST", app, headers, path, q, body).await
            },
        )
        .put(
            "/mlflow-ui/{*path}",
            |State(app): State<Shared>,
             headers: HeaderMap,
             Path(path): Path<String>,
             RawQuery(q): RawQuery,
             body: Bytes| async move { with_body("PUT", app, headers, path, q, body).await },
        )
        .patch(
            "/mlflow-ui/{*path}",
            |State(app): State<Shared>,
             headers: HeaderMap,
             Path(path): Path<String>,
             RawQuery(q): RawQuery,
             body: Bytes| async move {
                with_body("PATCH", app, headers, path, q, body).await
            },
        )
        .delete(
            "/mlflow-ui/{*path}",
            |State(app): State<Shared>,
             headers: HeaderMap,
             Path(path): Path<String>,
             RawQuery(q): RawQuery,
             body: Bytes| async move {
                with_body("DELETE", app, headers, path, q, body).await
            },
        )
        .post("/api/v1/workspaces/{ws}/mlflow-ui/sync", sync)
}
