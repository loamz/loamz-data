//! Superset's own screens in the console at `/superset-ui/` on `s-<workspace id>.<base>` (proposal 0019), the way `MLflow`'s and Airflow's are.
//!
//! Superset runs on loopback with `deploy/superset/loamz_superset`, which trusts one header this door sets on every request it forwards:
//! `X-Loamz-Identity: person|workspace|seconds|hmac`. The door also gives it the person's short token for the Data API (`X-Loamz-Token`), which
//! Superset's `loamz://` connection hands back on the statements it runs, so every chart is the viewer's own query under their own rights.
//! Nothing the browser sends under those names gets through: the forwarded request is built here. Superset's own sign-in, user and role pages
//! and API documents are not passed.

use std::{
    collections::HashMap,
    sync::{Mutex, OnceLock},
    time::Duration,
};

use axum::{
    Json,
    body::Bytes,
    extract::{Path, RawQuery, State},
    http::{HeaderMap, HeaderValue, Method, StatusCode, header},
    response::{IntoResponse, Redirect, Response},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use hmac::{Hmac, Mac};
use serde_json::{Value, json};
use sha2::Sha256;

use crate::{
    compute::service as compute_service,
    governance::workspaces::{
        model::Role,
        service as workspaces,
        tool_door::{self, Tool},
        ui_session,
    },
    kernel::{
        auth::Identity,
        error::{Error, Result},
        http::Routes,
        now_ms,
        state::{App, Shared},
    },
};

/// How Superset is framed.
const TOOL: Tool = Tool {
    name: "superset",
    cookie: "loamz_su",
    prefix: "/superset-ui",
    host_prefix: "s-",
    theme_key: "superset-theme-mode",
    theme_value: "d?'dark':'default'",
    place: "path:location.pathname+location.search",
    place_listeners: "",
    on_start: "",
};

/// A viewer is sent to the list of dashboards from every other page, so its menu does not offer them: only Dashboards stays.
const VIEWER_HIDE: &str = "<style>#main-menu li:has(>[data-menu-id$='-Charts']),#main-menu li:has(>[data-menu-id$='-Datasets']),#main-menu li:has(>[data-menu-id$='-SQL Lab']),#main-menu li:has(>[data-menu-id$='-new-dropdown']){display:none!important}</style>";

/// What the console already gives and Superset must not show a second time: its Settings and theme menus (its logo stays: it is their product;
/// the person is signed in by the console, and the console's light or dark is the one that counts). And SQL Lab's database choice: a workspace has
/// exactly one database, so only its catalog and schema are chosen (and compute, by our own picker).
const HIDE: &str = concat!(
    "<style>",
    "*{scrollbar-width:thin;scrollbar-color:var(--loamz-border) transparent}",
    "#main-menu li:has(>[data-menu-id$='-settings']),#main-menu li:has(>[data-menu-id$='-theme-sub-menu']),",
    "#main-menu li:has(>[data-menu-id$='-language-submenu']),",
    "[data-test=DatabaseSelector]>button:first-child,[data-test=DatabaseSelector]>button:first-child+[data-test=right],",
    "[data-test=DatabaseSelector]>div:first-child{display:none!important}",
    ".ant-popover [data-test=DatabaseSelector]>h5{font-size:0!important}",
    ".ant-popover [data-test=DatabaseSelector]>h5::after{content:'Select catalog and schema';font-size:16px}",
    "body,.ant-layout,.ant-layout-content,.antd5-layout,.antd5-layout-content{background-color:var(--loamz-background)!important;color:var(--loamz-text)!important}",
    "#main-menu,.ant-layout-header,.antd5-layout-header,.main-nav{background-color:var(--loamz-background)!important;border-bottom:1px solid var(--loamz-border)!important;box-shadow:none!important}",
    "html[data-loamz-dark='1'] .navbar-brand img,html[data-loamz-dark='1'] [data-test='navbar-logo'] img{filter:brightness(1.25) contrast(1.05)!important;opacity:1!important}",
    ".ant-card,.ant-table-wrapper,.ant-table,.ant-modal-content,.antd5-card,.antd5-table-wrapper,.antd5-table,.antd5-modal-content{background-color:var(--loamz-card)!important;border-color:var(--loamz-border)!important;color:var(--loamz-text)!important}",
    ".ant-table-thead>tr>th,.antd5-table-thead>tr>th{background-color:var(--loamz-surface)!important;color:var(--loamz-muted)!important;border-color:var(--loamz-border)!important}",
    ".ant-table-tbody>tr:hover>td,.antd5-table-tbody>tr:hover>td{background-color:var(--loamz-surface)!important}",
    "html .ant-tabs .ant-tabs-tab.ant-tabs-tab-active .ant-tabs-tab-btn,html .antd5-tabs .antd5-tabs-tab.antd5-tabs-tab-active .antd5-tabs-tab-btn,.ant-tabs-tab.ant-tabs-tab-active .ant-tabs-tab-btn,.ant-menu-item-selected,.ant-menu-item-selected a,.ant-menu-submenu-selected,.ant-menu-submenu-selected *,.antd5-tabs-tab.antd5-tabs-tab-active .antd5-tabs-tab-btn,.antd5-menu-item-selected,.antd5-menu-item-selected a,.antd5-menu-submenu-selected,.antd5-menu-submenu-selected *{color:var(--loamz-text)!important}",
    ".ant-empty-description,.antd5-empty-description,[class*='EmptyState'],[class*='EmptyState'] *{color:var(--loamz-muted)!important}",
    ".ant-tabs-ink-bar,.antd5-tabs-ink-bar{background-color:var(--loamz-accent)!important}",
    ".ant-tabs-card>.ant-tabs-nav .ant-tabs-tab-active,.antd5-tabs-card>.antd5-tabs-nav .antd5-tabs-tab-active,[role='tab'][aria-selected='true']{background-color:color-mix(in srgb,var(--loamz-accent) 12%,var(--loamz-card))!important;border-color:var(--loamz-border)!important}",
    ".ant-tabs-card>.ant-tabs-nav .ant-tabs-tab-active *,.antd5-tabs-card>.antd5-tabs-nav .antd5-tabs-tab-active *,[role='tab'][aria-selected='true'],[role='tab'][aria-selected='true'] *{color:var(--loamz-text)!important}",
    "a{color:var(--loamz-text)}td a:hover{text-decoration:underline}",
    // A selected menu item (Favorite | Mine | All) is already the violet; the tab inside it must not add a second box of card colour over it.
    ".ant-menu-item [role='tab'][aria-selected='true'],.antd5-menu-item [role='tab'][aria-selected='true'],.ant-menu-item-selected [role='tab'],.antd5-menu-item-selected [role='tab']{background-color:transparent!important;border-color:transparent!important}",
    "[data-test='TableSelector'] *,[data-test='DatabaseSelector'] *,[class*='select-disabled'],[class*='select-disabled'] *{opacity:1!important}",
    "[data-test='TableSelector'] [class*='placeholder'],[class*='select-selection-placeholder'],[class*='Select'] [class*='placeholder'],input::placeholder{color:var(--loamz-muted)!important;opacity:1!important}",
    "</style>",
    // SQL Lab opens with no query tab, and with none its catalog and schema selectors are disabled or not drawn at all: open the first tab for the person
    // (once, when the page has just loaded and nothing is selectable yet).
    // SQL Lab opened with no catalog writes `FROM schema.table`, which Data refuses (it needs `catalog.schema.table`): open it on the person's first catalog,
    // theirs before the system ones, by Superset's own start-up parameters.
    "<script>(function(){if(location.pathname.indexOf('/sqllab')<0)return;var p=new URLSearchParams(location.search);if(p.get('catalog'))return;",
    "var api='/superset-ui/api/v1/database/';fetch(api+'?q=(filters:!((col:database_name,opr:neq,value:examples)))',{credentials:'include'}).then(function(r){return r.json()}).then(function(j){",
    "var d=(j.result||[])[0];if(!d)return;return fetch(api+d.id+'/catalogs/',{credentials:'include'}).then(function(r){return r.json()}).then(function(c){",
    "var rank=function(x){return x==='system'||x==='workspace'?1:0};var l=(c.result||[]).slice().sort(function(a,b){return rank(a)-rank(b)||(a<b?-1:1)});if(!l.length)return;",
    "p.set('dbid',d.id);p.set('catalog',l[0]);location.replace(location.pathname+'?'+p.toString())})}).catch(function(){})})();</script>",
    "<script>(function(){if(location.pathname.indexOf('/sqllab')<0)return;var n=0;var t=setInterval(function(){n++;if(n>60){clearInterval(t);return}",
    "var l=document.querySelector('[data-test=sql-editor-left-bar]');if(!l)return;",
    "if(l.querySelector('[data-test=DatabaseSelector] button:not(:disabled)')){clearInterval(t);return}",
    "var a=document.querySelector('[aria-label=\"Add a new tab\"],.ant-tabs-nav-add,[data-test=add-tab-icon]');if(a){a.click();clearInterval(t)}},500)})();</script>"
);

/// The person every service call to Superset is made as: it holds Superset's administrator role and only this server can sign for it.
const SERVICE: &str = "loamz-data";
const SERVICE_WORKSPACE: &str = "_service";

fn configured(app: &App) -> Result<(&str, &str)> {
    match (app.superset_url.as_deref(), app.superset_key.as_deref()) {
        (Some(url), Some(key)) => Ok((url.trim_end_matches('/'), key)),
        _ => Err(Error::Unavailable(
            "dashboards are not set up on this server".into(),
        )),
    }
}

/// `person|workspace|tier|seconds|name|email|hmac` for the security manager of `deploy/superset` (name and email base64url).
/// The tier Superset gives a person: a viewer reads dashboards, everyone above them can also make them (and ask SQL).
fn tier(role: Role) -> &'static str {
    if role == Role::Viewer {
        "viewer"
    } else {
        "editor"
    }
}

fn identity_header(
    key: &str,
    person: &str,
    workspace: &str,
    tier: &str,
    name: &str,
    email: &str,
) -> Option<String> {
    let seconds = now_ms() / 1000;
    let said = format!(
        "{person}|{workspace}|{tier}|{seconds}|{}|{}",
        URL_SAFE_NO_PAD.encode(name),
        URL_SAFE_NO_PAD.encode(email)
    );
    let mut mac = Hmac::<Sha256>::new_from_slice(key.as_bytes()).ok()?;
    mac.update(said.as_bytes());
    let hex = mac
        .finalize()
        .into_bytes()
        .iter()
        .fold(String::new(), |mut out, b| {
            use std::fmt::Write;
            let _ = write!(out, "{b:02x}");
            out
        });
    Some(format!("{said}|{hex}"))
}

fn http() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .timeout(Duration::from_mins(2))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap_or_default()
    })
}

/// A call to Superset's own API as this server (its administrator), for what only the server does: make a workspace's database.
async fn as_service(
    app: &App,
    method: Method,
    path: &str,
    body: Option<&Value>,
) -> Result<(u16, Value)> {
    let (base, key) = configured(app)?;
    let identity = identity_header(key, SERVICE, SERVICE_WORKSPACE, "editor", "", "")
        .ok_or_else(|| Error::Internal("Superset's key is not usable".into()))?;
    let mut request = http()
        .request(method, format!("{base}{}/{path}", TOOL.prefix))
        .header("X-Loamz-Identity", identity)
        .header(reqwest::header::ACCEPT, "application/json");
    if let Some(body) = body {
        request = request.json(body);
    }
    let reply = request.send().await.map_err(|e| {
        tracing::warn!(error = %e, "Superset did not answer");
        Error::Unavailable("Superset did not answer".into())
    })?;
    let status = reply.status().as_u16();
    let value = reply.json::<Value>().await.unwrap_or(Value::Null);
    Ok((status, value))
}

/// A person Superset has been told of: the workspace, the principal and the tier they had.
type Known = (String, String, &'static str);

/// Makes the workspace's people known to Superset, so a dashboard can be shared with someone who has not opened dashboards yet: each is asked
/// about as themselves, once while this server runs for each role they hold. What fails is tried again next time.
async fn make_known(app: &App, identity: &Identity, workspace: &str) -> Result<()> {
    static KNOWN: OnceLock<Mutex<std::collections::HashSet<Known>>> = OnceLock::new();
    let known = KNOWN.get_or_init(Mutex::default);
    let (base, key) = configured(app)?;
    let people = workspaces::user_members(app, workspace).await?;
    let wanted: Vec<(String, &'static str)> = {
        let seen = known
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        people
            .into_iter()
            .map(|(principal, role)| (principal, tier(role)))
            .filter(|(principal, tier)| {
                !seen.contains(&(workspace.to_owned(), principal.clone(), *tier))
            })
            .take(100)
            .collect()
    };
    if wanted.is_empty() {
        return Ok(());
    }
    let ids: Vec<String> = wanted
        .iter()
        .map(|(principal, _)| principal.clone())
        .collect();
    for shown in workspaces::people(app, identity, workspace, &ids).await? {
        let Some((principal, tier)) = wanted.iter().find(|(p, _)| *p == shown.principal) else {
            continue;
        };
        let person = principal.trim_start_matches("user:");
        let email = shown.email.unwrap_or_default();
        let Some(signed) = identity_header(key, person, workspace, tier, &shown.name, &email)
        else {
            continue;
        };
        let asked = http()
            .get(format!("{base}{}/api/v1/me/", TOOL.prefix))
            .header("X-Loamz-Identity", signed)
            .send()
            .await;
        if asked.is_ok_and(|r| r.status().is_success()) {
            known
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .insert((workspace.to_owned(), principal.clone(), tier));
        }
    }
    Ok(())
}

/// The workspace's database in Superset (`loamz-<workspace id>`, a `loamz://` connection to this server for that workspace), made once. People never make
/// databases; this is how a workspace gets its data into Superset.
///
/// # Errors
/// Superset is not set up, did not answer, or refused.
pub async fn ensure_workspace(app: &App, workspace: &str) -> Result<()> {
    static KNOWN: OnceLock<Mutex<std::collections::HashSet<String>>> = OnceLock::new();
    let known = KNOWN.get_or_init(Mutex::default);
    if known
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .contains(workspace)
    {
        return Ok(());
    }
    let name = format!("loamz-{workspace}");
    let (_, found) = as_service(
        app,
        Method::GET,
        &format!("api/v1/database/?q=(filters:!((col:database_name,opr:eq,value:'{name}')))"),
        None,
    )
    .await?;
    if found["count"].as_i64().unwrap_or(0) == 0 {
        let data = app
            .superset_data_url
            .as_deref()
            .ok_or_else(|| Error::Unavailable("LOAMZ_DATA_SUPERSET_DATA_URL is not set".into()))?;
        let (host, scheme) = match data.split_once("://") {
            Some((scheme, rest)) => (rest.trim_end_matches('/'), scheme),
            None => (data.trim_end_matches('/'), "https"),
        };
        let uri = format!("loamz://{workspace}@{host}/?scheme={scheme}");
        let (status, answer) = as_service(
            app,
            Method::POST,
            "api/v1/database/",
            Some(&json!({
                "database_name": name,
                "sqlalchemy_uri": uri,
                "expose_in_sqllab": true,
                "allow_dml": false,
                "allow_ctas": false,
                "allow_cvas": false,
                "allow_run_async": false,
                "allow_file_upload": false,
                // SQL Lab shows the workspace's catalogs and lets people switch between them.
                "extra": "{\"allow_multi_catalog\": true}",
            })),
        )
        .await?;
        // Two people opening dashboards at once both ask: the loser's refusal ("already exists") is as good as success.
        let exists = status == 422
            && as_service(
                app,
                Method::GET,
                &format!(
                    "api/v1/database/?q=(filters:!((col:database_name,opr:eq,value:'{name}')))"
                ),
                None,
            )
            .await
            .is_ok_and(|(_, found)| found["count"].as_i64().unwrap_or(0) > 0);
        if status != 201 && !exists {
            tracing::warn!(status, answer = %answer, "Superset refused the workspace's database");
            return Err(Error::Unavailable(
                "Superset could not make this workspace's database".into(),
            ));
        }
    }
    known
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .insert(workspace.to_owned());
    Ok(())
}

fn ws_of(identity: &Identity) -> Result<String> {
    identity.confined_to.clone().ok_or(Error::Unauthorized)
}

async fn open(State(app): State<Shared>, c: crate::governance::context::WsCtx) -> Result<Response> {
    configured(&app)?;
    ui_session::ensure_person(&c)?;
    ensure_workspace(&app, &c.workspace.id).await?;
    // Who can share needs everyone to be there to pick. Not worth failing the opening for.
    if c.standing.role() != Role::Viewer
        && let Err(e) = make_known(&app, &c.identity, &c.workspace.id).await
    {
        tracing::warn!(error = %e, "the workspace's people could not be made known to Superset");
    }
    let opened = ui_session::open_ticket(&app, &c.identity, &c.workspace.id).await?;
    Ok(tool_door::ticket_response(&TOOL, &opened))
}

async fn close(
    State(app): State<Shared>,
    c: crate::governance::context::WsCtx,
) -> Result<StatusCode> {
    ui_session::close_session(&app, &c.identity, &c.workspace.id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(serde::Deserialize)]
struct Exchange {
    ticket: String,
    dark: Option<String>,
    quiet: Option<String>,
    to: Option<String>,
}

/// Is this a place the frame may be opened at again (a reload, a shared link)? A page the door passes, on this server. SQL Lab keeps its
/// choice of database in the address, so it alone may carry a query, of plain names and values only.
fn reopens(place: &str) -> bool {
    let (path, query) = place.split_once('?').unwrap_or((place, ""));
    let plain = query
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b"_=&.%-".contains(&b));
    passed(path, &Method::GET)
        && !path.starts_with('/')
        && !path.contains("//")
        && !path.contains('#')
        && (query.is_empty() || (path == "sqllab/" && plain))
}

async fn exchange(
    State(app): State<Shared>,
    headers: HeaderMap,
    axum::extract::Query(q): axum::extract::Query<Exchange>,
) -> Result<Response> {
    // The root redirects (to the welcome page) and a redirect drops the query that carries light or dark: land on the page itself.
    let place =
        q.to.as_deref()
            .filter(|t| !t.is_empty())
            .unwrap_or("superset/welcome/");
    let opening_sql = place.starts_with("loamz/sql?") && !place.contains('#');
    let place = if opening_sql || reopens(place) {
        place
    } else {
        "superset/welcome/"
    };
    let joint = if place.contains('?') { '&' } else { '?' };
    let dark = match q.dark.as_deref() {
        Some("true") => format!("{joint}dark=true"),
        Some("false") => format!("{joint}dark=false"),
        _ => String::new(),
    };
    let to = format!("/superset-ui/{place}{dark}");
    tool_door::exchange(&app, &TOOL, &headers, &q.ticket, q.quiet.is_some(), &to).await
}

/// A browser asking for a page (not a script's fetch).
fn wants_page(headers: &HeaderMap) -> bool {
    headers
        .get(header::ACCEPT)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.contains("text/html"))
}

/// The pages a viewer may open: the list of dashboards and a dashboard.
fn viewer_page(path: &str) -> bool {
    path.starts_with("dashboard/") || path.starts_with("superset/dashboard/")
}

/// What of Superset's own the framed page may reach: its pages, files and API, not its sign-in, its user and role administration or its API documents.
fn passed(path: &str, method: &Method) -> bool {
    if path.is_empty() {
        return method == Method::GET;
    }
    if path
        .split('/')
        .any(|p| p == ".." || p == "." || p.contains('\\'))
        || path.len() > 1024
    {
        return false;
    }
    let first = path.split('/').next().unwrap_or("");
    let denied = [
        "login",
        "logout",
        "users",
        "roles",
        "userinfoeditview",
        "resetmypassword",
        "swagger",
        "openapi",
        "register",
    ];
    if denied.contains(&first.to_ascii_lowercase().as_str()) {
        return false;
    }
    // Who may make or change a database is Superset's own role check (a person's role cannot); the API of users, roles and security is not for the page.
    !(path.starts_with("api/v1/security")
        || path.starts_with("api/v1/user")
        || path.starts_with("api/v1/role"))
}

/// One person's token for Superset to hand the Data API, reused for three of its five minutes so a 90-second statement can finish.
async fn token_for(app: &App, identity: &Identity, workspace: &str) -> Result<String> {
    static KEPT: OnceLock<Mutex<HashMap<String, (i64, String)>>> = OnceLock::new();
    let kept = KEPT.get_or_init(Mutex::default);
    let key = format!("{workspace}:{}", identity.subject);
    let now = now_ms();
    let cached = kept
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .get(&key)
        .filter(|(until, _)| *until > now)
        .map(|(_, token)| token.clone());
    // Signing out ends the token while it is still kept here: ask before handing it on.
    if let Some(token) = cached
        && ui_session::authenticate_tool_token(app, &token)
            .await
            .is_ok()
    {
        return Ok(token);
    }
    let token = ui_session::tool_token(app, identity, workspace).await?;
    kept.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .insert(key, (now + 3 * 60_000, token.clone()));
    Ok(token)
}

#[allow(clippy::too_many_lines)]
async fn through(
    app: &Shared,
    headers: &HeaderMap,
    method: Method,
    path: &str,
    query: Option<String>,
    body: Bytes,
) -> Result<Response> {
    let identity = tool_door::who(app, &TOOL, headers).await?;
    // Superset puts its address in front of the logo's address twice when it is served under a prefix; one of them is dropped here.
    let path = path.strip_prefix("superset-ui/").unwrap_or(path);
    if !passed(path, &method) {
        return Err(Error::NotFound("not found".into()));
    }
    let (base, key) = configured(app)?;
    let workspace = ws_of(&identity)?;
    let role = workspaces::open(app, &identity, &workspace).await?.1.role();
    // A viewer is shown dashboards and nothing else: any other page they ask for (Home with its charts, the chart list, the chart editor) is
    // the list of dashboards instead. Only pages are turned away; what a dashboard itself fetches is its own business.
    if role == Role::Viewer && method == Method::GET && wants_page(headers) && !viewer_page(path) {
        let query = query
            .as_deref()
            .map_or_else(String::new, |q| format!("?{q}"));
        return Ok(
            Redirect::to(&format!("{}/dashboard/list/{query}", TOOL.prefix)).into_response(),
        );
    }
    let token = token_for(app, &identity, &workspace).await?;
    let signed = identity_header(
        key,
        &identity.subject,
        &workspace,
        tier(role),
        &identity.name,
        &identity.email,
    )
    .ok_or_else(|| Error::Internal("Superset's key is not usable".into()))?;
    let host = tool_door::host_of(headers)
        .split(',')
        .next()
        .unwrap_or("")
        .trim()
        .to_owned();
    let proto = if host.split(':').next().unwrap_or("").ends_with(".localhost") {
        "http"
    } else {
        "https"
    };
    let url = format!(
        "{base}{}/{path}{}",
        TOOL.prefix,
        query.map(|q| format!("?{q}")).unwrap_or_default()
    );
    let mut request = http()
        .request(method, url)
        .header("X-Loamz-Identity", signed)
        .header("X-Loamz-Token", token)
        .header("X-Forwarded-Host", host)
        .header("X-Forwarded-Proto", proto);
    for name in [
        header::CONTENT_TYPE,
        header::ACCEPT,
        header::ACCEPT_LANGUAGE,
        header::IF_NONE_MATCH,
        header::IF_MODIFIED_SINCE,
    ] {
        if let Some(value) = headers.get(&name) {
            request = request.header(name, value);
        }
    }
    let reply = request.body(body).send().await.map_err(|e| {
        tracing::warn!(error = %e, "Superset did not answer");
        Error::Unavailable("Superset did not answer".into())
    })?;
    let status = StatusCode::from_u16(reply.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
    let kept: Vec<(header::HeaderName, HeaderValue)> = [
        header::CONTENT_TYPE,
        header::ETAG,
        header::LAST_MODIFIED,
        header::CONTENT_DISPOSITION,
        header::LOCATION,
    ]
    .into_iter()
    .filter_map(|name| {
        reply
            .headers()
            .get(&name)
            .filter(|v| {
                name != header::LOCATION || v.to_str().is_ok_and(|l| l.starts_with(TOOL.prefix))
            })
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
        .map_err(|_| Error::Unavailable("Superset did not answer".into()))?;
    let mut response = if html {
        (
            status,
            String::from_utf8_lossy(&bytes).replacen(
                "</head>",
                &format!(
                    "{HIDE}{}{}</head>",
                    if role == Role::Viewer {
                        VIEWER_HIDE
                    } else {
                        ""
                    },
                    tool_door::bridge(&TOOL)
                ),
                1,
            ),
        )
            .into_response()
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
    tool_door::frame_headers(&TOOL, &mut response, headers);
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

/// SQL Lab's compute picker (the extension `deploy/superset/extensions/compute-picker`): the workspace's compute and the person's choice, on
/// Superset's own address and the person's cookie there. Viewers do not query, so they do not choose.
async fn compute(State(app): State<Shared>, headers: HeaderMap) -> Result<Json<Value>> {
    let identity = tool_door::who(&app, &TOOL, &headers).await?;
    let workspace = ws_of(&identity)?;
    let (all, chosen) = compute_service::compute_choice(&app, &identity, &workspace).await?;
    let items: Vec<Value> = all
        .into_iter()
        .map(|(t, up)| json!({"id": t.id, "name": t.name, "kind": t.kind, "up": up}))
        .collect();
    Ok(Json(json!({"items": items, "chosen": chosen})))
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Choose {
    compute: Option<String>,
}

async fn choose(State(app): State<Shared>, headers: HeaderMap, body: Bytes) -> Result<StatusCode> {
    let identity = tool_door::who(&app, &TOOL, &headers).await?;
    let workspace = ws_of(&identity)?;
    if workspaces::open(&app, &identity, &workspace)
        .await?
        .1
        .role()
        == Role::Viewer
    {
        return Err(Error::NotFound("not found".into()));
    }
    let asked: Choose = crate::kernel::http::json(&body)?;
    compute_service::choose_compute(&app, &identity, &workspace, asked.compute.as_deref()).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(serde::Deserialize)]
struct OpenSql {
    sql: Option<String>,
    catalog: Option<String>,
    schema: Option<String>,
    dark: Option<String>,
}

/// The workspace's database in Superset, by its id (SQL Lab's addresses name it so).
async fn database_id(app: &App, workspace: &str) -> Result<i64> {
    let name = format!("loamz-{workspace}");
    let (_, found) = as_service(
        app,
        Method::GET,
        &format!("api/v1/database/?q=(filters:!((col:database_name,opr:eq,value:'{name}')))"),
        None,
    )
    .await?;
    found["result"][0]["id"]
        .as_i64()
        .ok_or_else(|| Error::NotFound("not found".into()))
}

/// Opens SQL Lab with a statement in a new tab, on the workspace's own database (the console's "Open in SQL"): Superset's address for that needs
/// the database's id, which only this server knows.
async fn open_sql(
    State(app): State<Shared>,
    headers: HeaderMap,
    axum::extract::Query(q): axum::extract::Query<OpenSql>,
) -> Result<Response> {
    let identity = tool_door::who(&app, &TOOL, &headers).await?;
    let workspace = ws_of(&identity)?;
    ensure_workspace(&app, &workspace).await?;
    let id = database_id(&app, &workspace).await?;
    let mut address = reqwest::Url::parse("http://x/sqllab/")
        .map_err(|_| Error::Internal("SQL Lab has no address".into()))?;
    let mut to = address.query_pairs_mut();
    to.append_pair("dbid", &id.to_string());
    for (key, value) in [
        ("sql", &q.sql),
        ("catalog", &q.catalog),
        ("schema", &q.schema),
    ] {
        if let Some(v) = value.as_deref().filter(|v| !v.is_empty()) {
            to.append_pair(key, &v.chars().take(100_000).collect::<String>());
        }
    }
    if let Some(dark @ ("true" | "false")) = q.dark.as_deref() {
        to.append_pair("dark", dark);
    }
    drop(to);
    let query = address.query().unwrap_or_default();
    Ok(Redirect::to(&format!("{}/sqllab/?{query}", TOOL.prefix)).into_response())
}

/// The routes of the door.
#[must_use]
pub fn routes() -> Routes {
    Routes::new()
        .get("/superset-ui/loamz/compute", compute)
        .put("/superset-ui/loamz/compute", choose)
        .get("/superset-ui/loamz/sql", open_sql)
        .post("/api/v1/workspaces/{ws}/superset-ui/session", open)
        .delete("/api/v1/workspaces/{ws}/superset-ui/session", close)
        .get("/superset-ui/exchange", exchange)
        .get(
            "/superset-ui/",
            |State(app): State<Shared>, headers: HeaderMap, RawQuery(q): RawQuery| async move {
                through(&app, &headers, Method::GET, "", q, Bytes::new()).await
            },
        )
        .get("/superset-ui/{*path}", door!(Method::GET))
        .post("/superset-ui/{*path}", door!(Method::POST))
        .put("/superset-ui/{*path}", door!(Method::PUT))
        .patch("/superset-ui/{*path}", door!(Method::PATCH))
        .delete("/superset-ui/{*path}", door!(Method::DELETE))
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_reload_of_sql_lab_comes_back_to_it() {
        assert!(super::reopens("sqllab/"));
        assert!(super::reopens("sqllab/?dbid=1&catalog=nyc"));
        assert!(!super::reopens("sqllab/?next=//evil.example"));
        assert!(!super::reopens("dashboard/list/?x=1"));
        assert!(!super::reopens("//evil.example"));
    }
}
