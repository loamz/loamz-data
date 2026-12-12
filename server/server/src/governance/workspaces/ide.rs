//! The routes of a person's code editor (proposal 0010): open and stop it, and the sign-in check the proxy makes on every request to
//! `/ide/`. No SQL here: [`super::editor`] decides.

use axum::{
    Json,
    extract::State,
    http::{HeaderMap, HeaderName, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde::Serialize;
use utoipa::{OpenApi, ToSchema};

use super::editor;
use crate::{
    governance::context::WsCtx,
    kernel::{
        error::{Error, Result},
        http::Routes,
        openapi::Problem,
        state::Shared,
    },
};

/// The cookie the browser sends to `/ide/`. Only the proxy's check reads it.
pub const COOKIE: &str = "loamz_ide";

/// Set on the workspace's own site, for `/ide/` alone: not readable by a page's script, only over https, never sent from another site.
fn set_cookie(value: &str, max_age_s: i64) -> String {
    format!("{COOKIE}={value}; Max-Age={max_age_s}; Path=/ide/; HttpOnly; Secure; SameSite=Strict")
}

#[derive(Serialize, ToSchema)]
struct EditorSession {
    state: &'static str,
    expires_ms: i64,
    url: &'static str,
}

#[utoipa::path(
    post, path = "/api/v1/workspaces/{ws}/ide/session", operation_id = "ide_open", tag = "ide", params(("ws" = String, Path, description = "A workspace id.")),
    summary = "Open the caller's code editor in the workspace (a session), or renew it.",
    description = "The caller must be a person in the workspace. Replaces any session the caller had here: a new cookie and a new editor token (`et_…`, the person's rights in this workspace alone, 12 hours, handed to the editor and never returned). Sets the cookie `loamz_ide` (HttpOnly, Secure, SameSite=Strict, path `/ide/`) that the proxy's sign-in check reads. Answers `state` (`starting`, `running` or `failed`), `expires_ms` and `url` (`/ide/` on the same site). An editor token cannot open a session.",
    responses((status = 200, description = "The session, and the cookie", body = EditorSession, headers(("Set-Cookie" = String, description = "The workspace editor session cookie."))), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 403, description = "The caller lacks permission.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"), (status = 503, description = "The editor is not set up on this server", body = Problem, content_type = "application/problem+json"))
)]
async fn open(State(app): State<Shared>, c: WsCtx) -> Result<Response> {
    let opened = editor::open_session(&app, &c.identity, &c.workspace.id).await?;
    let seconds = ((opened.expires_ms - crate::kernel::now_ms()) / 1000).max(0);
    let mut response = Json(EditorSession {
        state: opened.state.as_str(),
        expires_ms: opened.expires_ms,
        url: "/ide/",
    })
    .into_response();
    response.headers_mut().insert(
        header::SET_COOKIE,
        HeaderValue::from_str(&set_cookie(&opened.cookie, seconds))
            .map_err(|_| Error::Internal("the cookie is not a header".into()))?,
    );
    // A session answer is for this caller alone.
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(response)
}

#[utoipa::path(
    delete, path = "/api/v1/workspaces/{ws}/ide/session", operation_id = "ide_stop", tag = "ide", params(("ws" = String, Path, description = "A workspace id.")),
    summary = "Stop the caller's code editor and end the session.",
    description = "Fine when there is none. Clears the cookie.",
    responses((status = 204, description = "Stopped", headers(("Set-Cookie" = String, description = "The workspace editor session cookie."))), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"))
)]
async fn stop(State(app): State<Shared>, c: WsCtx) -> Result<Response> {
    editor::close_session(&app, &c.identity, &c.workspace.id).await?;
    let mut response = StatusCode::NO_CONTENT.into_response();
    response.headers_mut().insert(
        header::SET_COOKIE,
        HeaderValue::from_str(&set_cookie("", 0))
            .map_err(|_| Error::Internal("the cookie is not a header".into()))?,
    );
    Ok(response)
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

/// The proxy's question (Caddy `forward_auth`): the request the browser made, as headers. 200 with who and where, or an error the
/// proxy hands straight back to the browser.
async fn auth(State(app): State<Shared>, headers: HeaderMap) -> Result<Response> {
    let cookie = cookie_of(&headers).ok_or(Error::Unauthorized)?;
    let host = headers
        .get("x-forwarded-host")
        .or_else(|| headers.get(header::HOST))
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let reached = editor::authorize(&app, cookie, host).await?;
    let mut response = StatusCode::OK.into_response();
    for (name, value) in [
        ("x-loamz-person", reached.person),
        ("x-loamz-workspace", reached.workspace),
        ("x-loamz-editor", reached.upstream),
    ] {
        response.headers_mut().insert(
            HeaderName::from_static(name),
            HeaderValue::from_str(&value)
                .map_err(|_| Error::Internal("a header value is not valid".into()))?,
        );
    }
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(response)
}

#[must_use]
pub fn routes() -> Routes {
    Routes::new()
        .post("/api/v1/workspaces/{ws}/ide/session", open)
        .delete("/api/v1/workspaces/{ws}/ide/session", stop)
        .get("/api/v1/ide/auth", auth)
}

/// This area's part of the `OpenAPI` document.
#[derive(OpenApi)]
#[openapi(paths(open, stop), components(schemas(Problem)))]
pub struct Doc;
