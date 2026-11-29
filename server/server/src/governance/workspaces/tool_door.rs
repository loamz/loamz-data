//! What every framed tool has in common (proposal 0011, 0013, 0014; `docs/process/integrating-a-tool.md`): its own address next to the
//! workspace's site (`m-<id>`, `s-<id>`), a one-time ticket that becomes a cookie on that address, the check that the cookie stands for a
//! person of this workspace, the headers that let only the console frame it, and a small script that carries the console's theme, the place in
//! the tool and the renewal of the session across the origin boundary. A tool's door describes itself with a [`Tool`] and uses these functions;
//! what a tool passes, hides and asks of the tool itself stays in its own door.

use axum::{
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Redirect, Response},
};
use serde_json::json;

use super::ui_session;
use crate::kernel::{
    auth::Identity,
    error::{Error, Result},
    now_ms,
    state::App,
};

/// How one tool is framed.
pub struct Tool {
    /// Short name used in the messages between the page and the console (`mlflow` makes `mlflow-place`, `mlflow-theme`, `mlflow-ticket`).
    pub name: &'static str,
    /// The cookie the browser sends to the tool's path.
    pub cookie: &'static str,
    /// The tool's path on its own address, without a trailing slash (`/mlflow-ui`).
    pub prefix: &'static str,
    /// The start of its host's first label (`m-` for `m-<id>.<base>`).
    pub host_prefix: &'static str,
    /// The local-storage key the tool reads its light or dark from, and a JavaScript expression of `d` (a boolean) giving the value it stores.
    pub theme_key: &'static str,
    pub theme_value: &'static str,
    /// The body of the object sent to the console as the place (`hash:location.hash`), and extra listeners that should say it again.
    pub place: &'static str,
    pub place_listeners: &'static str,
    /// Script run once the theme key is set (the tool's own use of it).
    pub on_start: &'static str,
}

/// The host the request came to: what a proxy forwarded, else the request's own.
#[must_use]
pub fn host_of(headers: &HeaderMap) -> &str {
    headers
        .get("x-forwarded-host")
        .or_else(|| headers.get(header::HOST))
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
}

/// The cookie of a tool's own address. The console's site and the tool's are siblings under one base, so the browser sends a `Strict` cookie to
/// the framed page; on `*.localhost`, where each name is a site of its own, only `None` is sent (development only).
#[must_use]
pub fn set_cookie(tool: &Tool, value: &str, max_age_s: i64, host: &str) -> String {
    let name = host
        .split(',')
        .next()
        .unwrap_or("")
        .trim()
        .split(':')
        .next()
        .unwrap_or("");
    let same_site = if name.ends_with(".localhost") {
        "None"
    } else {
        "Strict"
    };
    format!(
        "{}={value}; Max-Age={max_age_s}; Path={}/; HttpOnly; Secure; SameSite={same_site}",
        tool.cookie, tool.prefix
    )
}

/// The tool's cookie in a request, if there is one.
#[must_use]
pub fn cookie_of<'a>(tool: &Tool, headers: &'a HeaderMap) -> Option<&'a str> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|pair| pair.trim().strip_prefix(tool.cookie)?.strip_prefix('='))
        .find(|v| !v.is_empty())
}

/// Who is asking: the person the cookie stands for, on the site it was sent to.
///
/// # Errors
/// `Unauthorized` without a good cookie, `NotFound` on another workspace's site.
pub async fn who(app: &App, tool: &Tool, headers: &HeaderMap) -> Result<Identity> {
    let cookie = cookie_of(tool, headers).ok_or(Error::Unauthorized)?;
    ui_session::identity_of(app, cookie, host_of(headers)).await
}

/// What a framed page may do: be shown by the console's own site for this workspace and nobody else's, load nothing from elsewhere, never be kept.
pub fn frame_headers(tool: &Tool, response: &mut Response, headers: &HeaderMap) {
    // Only the console's own site for this workspace (`w-<id>.<base>`, the sibling of this address) may frame it.
    let ancestor = headers
        .get("x-forwarded-host")
        .or_else(|| headers.get(header::HOST))
        .and_then(|v| v.to_str().ok())
        .and_then(|h| h.split(',').next())
        .map(str::trim)
        .filter(|h| {
            h.starts_with(tool.host_prefix)
                && h.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-.:".contains(&b))
        })
        .map(|h| format!("w-{}", &h[tool.host_prefix.len()..]));
    let policy = format!(
        "frame-ancestors {}; base-uri 'self'; object-src 'none'",
        ancestor.as_deref().unwrap_or("'none'")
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

/// The answer to "give me a ticket": the ticket, when the session it opens ends, and where it is redeemed. Never kept by a cache.
#[must_use]
pub fn ticket_response(tool: &Tool, opened: &ui_session::Ticket) -> Response {
    let mut response = axum::Json(json!({
        "ticket": opened.ticket,
        "expires_ms": opened.expires_ms,
        "url": format!("{}/exchange", tool.prefix),
    }))
    .into_response();
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

/// Turns a ticket into the session cookie on the tool's own address. `quiet` answers 204 with the cookie (renewing from inside the page);
/// otherwise the browser is sent on to `to`.
///
/// # Errors
/// `Unauthorized` (no such ticket, used, too old, or the person left), `NotFound` (another workspace's address).
pub async fn exchange(
    app: &App,
    tool: &Tool,
    headers: &HeaderMap,
    ticket: &str,
    quiet: bool,
    to: &str,
) -> Result<Response> {
    let host = host_of(headers);
    let opened = ui_session::redeem(app, ticket, host).await?;
    let seconds = ((opened.expires_ms - now_ms()) / 1000).max(0);
    let mut response = if quiet {
        StatusCode::NO_CONTENT.into_response()
    } else {
        Redirect::to(to).into_response()
    };
    response.headers_mut().insert(
        header::SET_COOKIE,
        HeaderValue::from_str(&set_cookie(tool, &opened.cookie, seconds, host))
            .map_err(|_| Error::Internal("the cookie is not a header".into()))?,
    );
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(response)
}

/// The script put at the top of the tool's page, because the console and this page are different origins and cannot reach into each other.
/// It does three things and nothing else, and speaks only to the console's own site: starts the page in the console's light or dark (the query
/// `dark`); tells the console where in the tool the person is (a router moves with `pushState`, which says nothing); and, when the console says
/// so, changes the theme or renews the session with a fresh ticket.
#[must_use]
pub fn bridge(tool: &Tool) -> String {
    const TEMPLATE: &str = r"<script>(function(){var key='__KEY__';function enc(d){return __VALUE__}var allow=['--loamz-background','--loamz-surface','--loamz-card','--loamz-card-hover','--loamz-side','--loamz-side2','--loamz-border','--loamz-text','--loamz-muted','--loamz-accent','--loamz-accent-2'];var cRe=/^(#[0-9a-fA-F]{3,8}|rgba?\([0-9.,\s%]+\)|oklch\([0-9.,\s%/]+\)|hsl\([0-9.,\s%]+\))$/;function applyTokens(t){if(!t||typeof t!=='object')return;var clean={},r=document.documentElement.style;for(var i=0;i<allow.length;i++){var k=allow[i],v=t[k];if(typeof v==='string'&&v.length<=64&&cRe.test(v.trim())){r.setProperty(k,v.trim());clean[k]=v.trim()}}try{sessionStorage.setItem('loamz-tokens',JSON.stringify(clean))}catch(e){}}try{var cached=sessionStorage.getItem('loamz-tokens');if(cached)applyTokens(JSON.parse(cached))}catch(e){}try{var q=new URLSearchParams(location.search);if(q.has('dark')){var isD=q.get('dark')==='true';localStorage.setItem(key,enc(isD));document.documentElement.dataset.loamzDark=isD?'1':'0';q.delete('dark');history.replaceState(null,'',location.pathname+(q.toString()?'?'+q.toString():'')+location.hash)}else{document.documentElement.dataset.loamzDark=localStorage.getItem(key)===enc(true)?'1':'0'}}catch(e){}__START__var parentOrigin=location.protocol+'//w-'+location.host.slice(2);function ready(){try{parent.postMessage({loamz:'__NAME__-ready'},parentOrigin)}catch(e){}}function say(){try{parent.postMessage({loamz:'__NAME__-place',__PLACE__},parentOrigin)}catch(e){}}['pushState','replaceState'].forEach(function(n){var o=history[n];history[n]=function(){var r=o.apply(this,arguments);say();return r}});__LISTEN__addEventListener('DOMContentLoaded',ready);addEventListener('popstate',say);addEventListener('load',function(){ready();say()});addEventListener('message',function(e){if(e.origin!==parentOrigin||!e.data)return;if(e.data.loamz==='__NAME__-tokens'){applyTokens(e.data.tokens);return}if(e.data.loamz==='__NAME__-theme'){try{localStorage.setItem(key,enc(!!e.data.dark));document.documentElement.dataset.loamzDark=e.data.dark?'1':'0'}catch(x){}location.reload()}if(e.data.loamz==='__NAME__-ticket'&&typeof e.data.ticket==='string'){fetch('__PREFIX__/exchange?quiet=1&ticket='+encodeURIComponent(e.data.ticket),{credentials:'same-origin'})}})})();</script>";
    TEMPLATE
        .replace("__KEY__", tool.theme_key)
        .replace("__VALUE__", tool.theme_value)
        .replace("__START__", tool.on_start)
        .replace("__NAME__", tool.name)
        .replace("__PLACE__", tool.place)
        .replace("__LISTEN__", tool.place_listeners)
        .replace("__PREFIX__", tool.prefix)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use axum::http::HeaderName;

    const TOOL: Tool = Tool {
        name: "x",
        cookie: "loamz_x",
        prefix: "/x-ui",
        host_prefix: "x-",
        theme_key: "mode",
        theme_value: "d?'dark':'light'",
        place: "path:location.pathname",
        place_listeners: "",
        on_start: "",
    };

    fn headers(host: &str) -> HeaderMap {
        let mut h = HeaderMap::new();
        h.insert(HeaderName::from_static("host"), host.parse().unwrap());
        h
    }

    #[test]
    fn the_cookie_is_strict_except_on_localhost() {
        assert!(set_cookie(&TOOL, "v", 60, "x-1.data.example").contains("SameSite=Strict"));
        assert!(set_cookie(&TOOL, "v", 60, "x-1.localhost:5180").contains("SameSite=None"));
        assert!(
            set_cookie(&TOOL, "v", 60, "x-1.data.example")
                .contains("Path=/x-ui/; HttpOnly; Secure")
        );
    }

    #[test]
    fn only_this_tools_cookie_is_read() {
        let mut h = headers("x-1.data.example");
        h.insert(
            header::COOKIE,
            "a=b; loamz_xy=no; loamz_x=yes; c=d".parse().unwrap(),
        );
        assert_eq!(cookie_of(&TOOL, &h), Some("yes"));
        let mut other = headers("x-1.data.example");
        other.insert(header::COOKIE, "loamz_ml=no".parse().unwrap());
        assert_eq!(cookie_of(&TOOL, &other), None);
    }

    #[test]
    fn only_the_sibling_console_site_may_frame_it() {
        let mut response = Response::new(axum::body::Body::empty());
        frame_headers(&TOOL, &mut response, &headers("x-abc.data.example"));
        assert_eq!(
            response.headers()[header::CONTENT_SECURITY_POLICY],
            "frame-ancestors w-abc.data.example; base-uri 'self'; object-src 'none'"
        );
        let mut elsewhere = Response::new(axum::body::Body::empty());
        frame_headers(&TOOL, &mut elsewhere, &headers("evil.example"));
        assert!(
            elsewhere.headers()[header::CONTENT_SECURITY_POLICY]
                .to_str()
                .unwrap()
                .starts_with("frame-ancestors 'none'")
        );
    }

    #[test]
    fn the_bridge_speaks_only_its_own_messages_and_renews_at_its_own_path() {
        let script = bridge(&TOOL);
        assert!(
            script.contains("'x-place'")
                && script.contains("'x-theme'")
                && script.contains("'x-ticket'")
                && script.contains("'x-tokens'")
                && script.contains("'x-ready'")
        );
        assert!(script.contains("fetch('/x-ui/exchange?quiet=1&ticket='"));
        assert!(
            !script.contains("__"),
            "every placeholder is filled: {script}"
        );
    }
}
