//! The door in front of `MLflow`'s own screens, framed in the console at `/mlflow-ui/` (proposal 0011). The browser holds the cookie
//! `loamz_ml` (`HttpOnly`, Secure, `SameSite=Strict`, path `/mlflow-ui/`) that `POST /api/v1/workspaces/{ws}/mlflow-ui/session` set; every
//! request here is checked against it, on the workspace's own site, and answers as that person. The page's shell and its static files come
//! from `MLflow` and hold no tenant data; every other call the UI makes is refused until it has its own check (stage 3).

use axum::{
    body::{Body, Bytes},
    extract::{Path, RawQuery, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};

use super::{service::fetch_raw, ui};
use crate::{
    governance::{
        context::WsCtx,
        workspaces::{
            tool_door::{self, Tool},
            ui_session,
        },
    },
    kernel::{
        auth::Identity,
        error::{Error, Result},
        http::Routes,
        state::Shared,
    },
};

/// How `MLflow` is framed: its cookie, its address, the key it reads its light or dark from, and the place its hash router keeps.
const TOOL: Tool = Tool {
    name: "mlflow",
    cookie: "loamz_ml",
    prefix: "/mlflow-ui",
    host_prefix: "m-",
    theme_key: "_mlflow_dark_mode_toggle_enabled",
    theme_value: "String(d)",
    place: "hash:location.hash",
    place_listeners: "addEventListener('hashchange',say);",
    on_start: "",
};

/// The links of `MLflow`'s sidebar that lead to what we do not govern yet (its gateway administration, settings and docs, and the evaluation and
/// dashboard features that answer empty; its Playground is served through our gateway door, `ai::gateway::playground`). Hidden by a style added to its page, which changes nothing else; as each is governed, its line goes.
const NOT_YET: [&str; 9] = [
    "#/gateway",
    "#/settings",
    "mlflow.org",
    "/issues",
    "/dashboard",
    "/chat-sessions",
    "/judges",
    "/review-queue",
    "/datasets",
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
    // Role-based styling using the console's computed --loamz-* tokens: neutral greys, one border, violet for links/selected/focus, orange for primary actions.
    let side = concat!(
        "body,main,main>div{background-color:var(--loamz-background)!important;color:var(--loamz-text)!important;",
        "font-family:'Geist Variable','Geist',-apple-system,BlinkMacSystemFont,'Segoe UI',Roboto,sans-serif!important}",
        "aside,div:has(>aside){background-image:none!important;background-color:var(--loamz-side2,var(--loamz-surface))!important;border-color:var(--loamz-border)!important}",
        // Link text is the page's text colour, not the accent (a whole menu or card is a link here): violet only marks what is selected.
        "a:not([class*='btn']),[class*='breadcrumb'] a{color:var(--loamz-text)!important}a:not([class*='btn']) span{color:inherit!important}td a,[class*='breadcrumb'] a{font-weight:500}td a:hover,[class*='breadcrumb'] a:hover{text-decoration:underline!important}",
        "aside a[aria-current='page'],[role='tab'][aria-selected='true']{color:var(--loamz-text)!important;background-color:color-mix(in srgb,var(--loamz-accent) 12%,transparent)!important}",
        "thead th,[role='columnheader']{background-color:var(--loamz-surface)!important;color:var(--loamz-muted)!important;border-color:var(--loamz-border)!important}",
        "tr:hover td,[role='row']:hover [role='gridcell']{background-color:var(--loamz-card)!important}",
        "button[class*='primary']:not([disabled]),button[class*='primary']:not([disabled]) *{background-color:var(--loamz-accent-2)!important;border-color:var(--loamz-accent-2)!important}",
        "html[data-loamz-dark='1'] button[class*='primary']:not([disabled]),html[data-loamz-dark='1'] button[class*='primary']:not([disabled]) *{color:var(--loamz-background)!important}",
        "html:not([data-loamz-dark='1']) button[class*='primary']:not([disabled]),html:not([data-loamz-dark='1']) button[class*='primary']:not([disabled]) *{color:var(--loamz-text)!important}",
        "button:not([class*='primary']):not([disabled]),button:not([class*='primary']):not([disabled]) svg{border-color:var(--loamz-border)!important;color:var(--loamz-text)!important}"
    );
    format!(
        "<style>{}{side}</style>",
        links.chain(parts).collect::<String>()
    )
}

/// Under its logo `MLflow` prints its own version. That is its business, not the person's: the element has no stable name (its classes are
/// generated), so the one in the sidebar whose whole text is a version number is hidden, now and when the page draws it later. The footer of its
/// sidebar keeps a divider line once its links (settings, docs) are hidden: an empty block with a top border there is hidden too.
const NO_VERSION: &str = r"<script>(function(){function go(){document.querySelectorAll('aside span').forEach(function(e){if(!e.children.length&&/^v?\d+\.\d+\.\d+/.test(e.textContent.trim()))e.style.display='none'});document.querySelectorAll('aside div').forEach(function(e){if(e.style.display!=='none'&&!e.innerText.trim()&&!e.querySelector('input')&&parseFloat(getComputedStyle(e).borderTopWidth)>0&&e.getBoundingClientRect().height<40)e.style.display='none'})}new MutationObserver(go).observe(document.documentElement,{childList:true,subtree:true});addEventListener('DOMContentLoaded',go)})();</script>";

/// `MLflow` has two sides, `GenAI` and model training, with a switch in its sidebar. The console has a place for each, so the one asked for in the
/// address is remembered where `MLflow` looks for it (its own links drop it), and the switch is not shown.
const ONE_SIDE: &str = r"<script>(function(){var m=/[?&]workflowType=(genai|machine_learning)/.exec(location.hash);if(m){try{localStorage.setItem('mlflow.workflowType_v1',JSON.stringify(m[1]))}catch(e){}}function go(){document.querySelectorAll('aside [role=button]').forEach(function(b){if(b.textContent.trim()==='Model training'&&b.parentElement)b.parentElement.style.display='none'})}new MutationObserver(go).observe(document.documentElement,{childList:true,subtree:true});addEventListener('DOMContentLoaded',go)})();</script>";

/// In this `MLflow` the Playground is a tab of an experiment, not a place of the sidebar, and people look for it in the sidebar. This adds the link
/// after "AI Registry" (the same link, copied, so it looks like its neighbours): it opens the Playground of the first experiment the person can see,
/// or the experiments (to create one) when there is none. Added again whenever the page redraws its sidebar.
const PLAYGROUND_LINK: &str = r"<script>(function(){function go(){var a=document.querySelector('aside a[href*=\x22#/prompts\x22]');if(!a||document.querySelector('[data-loamz-playground]'))return;var c=a.cloneNode(true);c.setAttribute('data-loamz-playground','1');c.removeAttribute('aria-current');var w=(a.getAttribute('href').match(/workspace=[^&]*/)||[''])[0];c.setAttribute('href','#/experiments'+(w?'?'+w:''));var t=document.createTreeWalker(c,NodeFilter.SHOW_TEXT),n;while(n=t.nextNode()){if(n.nodeValue.trim()==='AI Registry'){n.nodeValue='Playground';break}}c.addEventListener('click',function(ev){ev.preventDefault();ev.stopPropagation();fetch('ajax-api/2.0/mlflow/experiments/search',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({max_results:1,view_type:'ACTIVE_ONLY'})}).then(function(r){return r.json()}).then(function(j){var e=j.experiments&&j.experiments[0];if(e){location.hash='#/experiments/'+e.experiment_id+'/playground'+(w?'?'+w:'')}else{location.hash='#/experiments'+(w?'?'+w:'');var m=document.createElement('div');m.textContent='The Playground works inside an experiment. Create one (Create experiment), then click Playground again.';m.style.cssText='position:fixed;left:50%;top:16px;transform:translateX(-50%);z-index:99999;max-width:420px;padding:10px 14px;border-radius:8px;font-size:13px;background:var(--loamz-card);color:var(--loamz-text);border:1px solid var(--loamz-border);box-shadow:0 4px 16px rgba(0,0,0,.2)';document.body.appendChild(m);setTimeout(function(){m.remove()},9000)}}).catch(function(){location.hash='#/experiments'+(w?'?'+w:'')})},true);a.parentNode.insertBefore(c,a.nextSibling);var g=c.cloneNode(true);g.setAttribute('data-loamz-gateway','1');var u=document.createTreeWalker(g,NodeFilter.SHOW_TEXT),m;while(m=u.nextNode()){if(m.nodeValue.trim()==='Playground'){m.nodeValue='AI Gateway';break}}g.setAttribute('href','#/loamz-gateway');g.addEventListener('click',function(ev){ev.preventDefault();ev.stopPropagation();parent.postMessage({loamz:'mlflow-open',to:'gateway'},'*')},true);c.parentNode.insertBefore(g,c.nextSibling)}new MutationObserver(go).observe(document.documentElement,{childList:true,subtree:true});addEventListener('DOMContentLoaded',go)})();</script>";

/// `MLflow` paints itself with a Databricks design system (blue accents and blue-greys in dark mode). Instead of hue-rotating, map its
/// generated CSS rules by role onto the console's `--loamz-*` tokens while leaving chart and run-colour dots untouched.
const DARK_FIX: &str = r"<script>(function(){var dark=false;try{dark=localStorage.getItem('_mlflow_dark_mode_toggle_enabled')==='true'}catch(e){}function toHsl(r,g,b){r/=255;g/=255;b/=255;var mx=Math.max(r,g,b),mn=Math.min(r,g,b),l=(mx+mn)/2,h=0,s=0,d=mx-mn;if(d){s=l>.5?d/(2-mx-mn):d/(mx+mn);h=mx===r?(g-b)/d+(g<b?6:0):mx===g?(b-r)/d+2:(r-g)/d+4;h*=60}return[h,s,l]}function fx(p,v){return v.replace(/#[0-9a-f]{6}\b|rgba?\([^)]*\)/gi,function(c){var r,g,b;if(c[0]==='#'){r=parseInt(c.substr(1,2),16);g=parseInt(c.substr(3,2),16);b=parseInt(c.substr(5,2),16)}else{var m=c.match(/[\d.]+/g);if(!m||m.length<3)return c;r=+m[0];g=+m[1];b=+m[2]}var mx=Math.max(r,g,b),mn=Math.min(r,g,b),hsl=toHsl(r,g,b);if(hsl[1]>=.35&&hsl[0]>=195&&hsl[0]<=255&&mx-mn>40){if(p==='background-color'||p==='background')return hsl[2]>0.85?'color-mix(in srgb, var(--loamz-accent) 12%, transparent)':c;return'var(--loamz-accent)'}if(dark&&mx!==mn&&mx-mn<=28&&mx<=110){var l=Math.round(.299*r+.587*g+.114*b);if(/^(border|outline)/.test(p)||l>=50)return'color-mix(in srgb, var(--loamz-text) 22%, var(--loamz-surface))';return l<28?'var(--loamz-background)':l<36?'var(--loamz-surface)':'var(--loamz-card)'}return c})}function proc(rule){try{var sel=rule.selectorText||'';if(/\b(svg|circle|path|recharts|plotly)\b/i.test(sel))return;var st=rule.style;if(st){for(var i=0;i<st.length;i++){var p=st[i],v=st.getPropertyValue(p),n=fx(p,v);if(n!==v)st.setProperty(p,n,st.getPropertyPriority(p))}}if(rule.cssRules)for(var j=0;j<rule.cssRules.length;j++)proc(rule.cssRules[j])}catch(e){}}function sheet(sh){try{for(var i=0;i<sh.cssRules.length;i++)proc(sh.cssRules[i])}catch(e){}}var ins=CSSStyleSheet.prototype.insertRule;CSSStyleSheet.prototype.insertRule=function(){var k=ins.apply(this,arguments);try{proc(this.cssRules[k])}catch(e){}return k};function all(){for(var i=0;i<document.styleSheets.length;i++)sheet(document.styleSheets[i])}new MutationObserver(function(ms){ms.forEach(function(m){m.addedNodes.forEach(function(n){if(n.tagName==='STYLE')sheet(n.sheet);if(n.tagName==='LINK')n.addEventListener('load',all)})})}).observe(document.documentElement,{childList:true,subtree:true});addEventListener('DOMContentLoaded',all);addEventListener('load',all)})();</script>";

/// Brings `MLflow`'s roles for the caller in step with what the catalog says they may do (native mode; nothing to do otherwise).
async fn sync(State(app): State<Shared>, c: WsCtx) -> Result<StatusCode> {
    ui_session::ensure_person(&c)?;
    super::native::sync_person(&app, &c).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn open(State(app): State<Shared>, c: WsCtx) -> Result<Response> {
    let opened = ui_session::open_ticket(&app, &c.identity, &c.workspace.id).await?;
    super::native::sync_person(&app, &c).await?;
    Ok(tool_door::ticket_response(&TOOL, &opened))
}

async fn close(State(app): State<Shared>, c: WsCtx) -> Result<StatusCode> {
    ui_session::close_session(&app, &c.identity, &c.workspace.id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(serde::Deserialize)]
struct Exchange {
    ticket: String,
    /// The console's light or dark, so the page starts in it (`true` or `false`).
    dark: Option<String>,
    /// Renewing from inside the page: answer with nothing but the cookie.
    quiet: Option<String>,
}

/// Turns a ticket into a session cookie on `MLflow`'s own address, and sends the browser on to the page. The fragment of the address the
/// browser came with (where in `MLflow` to be) survives the redirect.
async fn exchange(
    State(app): State<Shared>,
    headers: HeaderMap,
    axum::extract::Query(q): axum::extract::Query<Exchange>,
) -> Result<Response> {
    let to = match q.dark.as_deref() {
        Some("true") => "/mlflow-ui/?dark=true",
        Some("false") => "/mlflow-ui/?dark=false",
        _ => "/mlflow-ui/",
    };
    tool_door::exchange(&app, &TOOL, &headers, &q.ticket, q.quiet.is_some(), to).await
}

/// Who is asking: the person the cookie stands for, on the site it was sent to.
async fn who(app: &Shared, headers: &HeaderMap) -> Result<Identity> {
    tool_door::who(app, &TOOL, headers).await
}

/// What a framed page may do: be shown by the console's own site and nobody else's, load nothing from elsewhere, never be kept.
fn frame_headers(response: &mut Response, headers: &HeaderMap) {
    tool_door::frame_headers(&TOOL, response, headers);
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
        &format!(
            "{}{DARK_FIX}{NO_VERSION}{ONE_SIDE}{PLAYGROUND_LINK}{}</head>",
            tool_door::bridge(&TOOL),
            hide_ungoverned()
        ),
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
    frame_headers(&mut response, &headers);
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
        frame_headers(&mut response, &headers);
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
        .get("/mlflow-ui/exchange", exchange)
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
