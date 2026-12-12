//! A person's code editor (proposal 0010, stage 1): the session and its cookie, the proxy's sign-in check, and the editor token that
//! makes the editor the person, in one workspace and nowhere else. On `SQLite` and on `Postgres`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::too_many_lines)]

use crate::common;

use axum::body::Body;
use common::{ACME, FakeEditorHost, Server, Who, ana, bob, cy, fresh_db, server};
use loamz_data_server::kernel::hash_secret;
use serde_json::{Value, json};

/// Runs one scenario on `SQLite`, and the same scenario on `Postgres`.
macro_rules! both {
    ($name:ident) => {
        mod $name {
            use super::*;
            #[tokio::test]
            async fn sqlite() {
                super::$name(server(fresh_db(false).await).await).await;
            }
            #[tokio::test]
            #[ignore = "needs LOAMZ_TEST_POSTGRES_URL"]
            async fn postgres() {
                super::$name(server(fresh_db(true).await).await).await;
            }
        }
    };
}

fn session_url(ws: &str) -> String {
    format!("/api/v1/workspaces/{ws}/ide/session")
}

/// The proxy's question, as Caddy asks it: the browser's `Cookie` header, as it is, and the site it called.
async fn check_raw(s: &Server, cookie_header: Option<&str>, host: &str) -> common::Reply {
    let mut headers = vec![("x-forwarded-host", host)];
    if let Some(c) = cookie_header {
        headers.push(("cookie", c));
    }
    s.send_with_headers("GET", "/api/v1/ide/auth", None, Body::empty(), &headers)
        .await
}

/// The same with our cookie among others, on the site of workspace `site_of`.
async fn check(s: &Server, cookie: Option<&str>, site_of: &str) -> common::Reply {
    let host = format!("w-{site_of}.data.test");
    let header = cookie.map(|c| format!("a=b; loamz_ide={c}; c=d"));
    check_raw(s, header.as_deref(), &host).await
}

/// The value of the cookie a session answer set.
fn cookie_of(reply: &common::Reply) -> String {
    let set = reply.header("set-cookie");
    set.strip_prefix("loamz_ide=")
        .and_then(|rest| rest.split(';').next())
        .unwrap_or("")
        .to_owned()
}

/// Opens a person's editor: the cookie they were given and the token their editor was handed.
async fn open_editor(s: &Server, ws: &str, who: &Who) -> (String, String) {
    let r = s.post(&session_url(ws), who, json!({})).await;
    assert_eq!(r.status, 200, "{}", r.text());
    (cookie_of(&r), s.editors.last_token(&who.sub).unwrap())
}

async fn as_editor(
    s: &Server,
    token: &str,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> common::Reply {
    s.bearer(method, path, token, body).await
}

async fn count(s: &Server, sql: &'static str, value: &str) -> i64 {
    sqlx::query_scalar(sql)
        .bind(value)
        .fetch_one(s.app.db.pool())
        .await
        .unwrap()
}

async fn run(s: &Server, sql: &'static str) {
    sqlx::query(sql).execute(s.app.db.pool()).await.unwrap();
}

async fn actions(s: &Server) -> Vec<String> {
    sqlx::query_scalar("SELECT action FROM audit WHERE org_id = $1")
        .bind(ACME)
        .fetch_all(s.app.db.pool())
        .await
        .unwrap()
}

async fn the_session_is_for_members_and_a_new_one_replaces_the_old(s: Server) {
    let ws = s.acme().await;
    s.assign(&ws, &[&bob()]).await;
    let url = session_url(&ws);

    // A member opens the editor: state, expiry, the site's own `/ide/`, and a cookie that scripts cannot read.
    let first = s.post(&url, &ana(), json!({})).await;
    assert_eq!(first.status, 200, "{}", first.text());
    let body = first.json();
    assert_eq!(body["state"], "running");
    assert_eq!(body["url"], "/ide/");
    assert!(body["expires_ms"].as_i64().unwrap() > loamz_data_server::kernel::now_ms());
    let set = first.header("set-cookie");
    for part in [
        "loamz_ide=",
        "HttpOnly",
        "Secure",
        "SameSite=Strict",
        "Path=/ide/",
    ] {
        assert!(set.contains(part), "{part} missing from {set}");
    }
    assert_eq!(first.header("cache-control"), "no-store");
    let cookie = cookie_of(&first);
    assert!(cookie.len() > 40, "{cookie}");

    // The host was asked for Ana's editor with a token for it, which the answer never shows.
    let token = s
        .editors
        .last_token("ana")
        .expect("the editor was asked for");
    assert!(token.starts_with("et_"));
    assert!(!first.text().contains(&token) && !set.contains(&token));

    // Only hashes are kept.
    let tokens = "SELECT COUNT(*) FROM editor_tokens WHERE token_hash = $1";
    let sessions = "SELECT COUNT(*) FROM editor_sessions WHERE id_hash = $1";
    assert_eq!(count(&s, tokens, &token).await, 0);
    assert_eq!(count(&s, tokens, &hash_secret(&token)).await, 1);
    assert_eq!(count(&s, sessions, &cookie).await, 0);
    assert_eq!(count(&s, sessions, &hash_secret(&cookie)).await, 1);

    // Someone outside the workspace finds nothing; nobody signed in gets 401.
    assert_eq!(s.post(&url, &cy(), json!({})).await.status, 404);
    assert_eq!(s.send("POST", &url, None, Body::empty()).await.status, 401);

    // Opening again replaces everything: a new cookie and token, and the old ones stop at once.
    let second = s.post(&url, &ana(), json!({})).await;
    assert_eq!(second.status, 200);
    let renewed = cookie_of(&second);
    assert_ne!(renewed, cookie);
    let new_token = s.editors.last_token("ana").unwrap();
    assert_ne!(new_token, token);
    assert_eq!(check(&s, Some(&cookie), &ws).await.status, 401);
    assert_eq!(check(&s, Some(&renewed), &ws).await.status, 200);
    assert_eq!(
        as_editor(&s, &token, "GET", "/api/v1/me", None)
            .await
            .status,
        401
    );
    assert_eq!(
        as_editor(&s, &new_token, "GET", "/api/v1/me", None)
            .await
            .status,
        200
    );
    let one = "SELECT COUNT(*) FROM editor_sessions WHERE workspace_id = $1";
    assert_eq!(count(&s, one, &ws).await, 1);

    // Opened and started are in the audit trail; a host that cannot start an editor says "failed" and the session still stands.
    let done = actions(&s).await;
    assert!(
        done.iter().any(|a| a == "workspace.editor.open"),
        "{done:?}"
    );
    assert!(
        done.iter().any(|a| a == "workspace.editor.start"),
        "{done:?}"
    );
    *s.editors.broken.lock().unwrap() = true;
    let failed = s.post(&url, &bob(), json!({})).await;
    assert_eq!(failed.status, 200, "{}", failed.text());
    assert_eq!(failed.json()["state"], "failed");
}
both!(the_session_is_for_members_and_a_new_one_replaces_the_old);

async fn the_proxy_check_lets_only_the_right_cookie_through_on_its_own_site(s: Server) {
    let ws = s.acme().await;
    let other = s.workspace(&ana(), ACME, "Second").await;
    s.assign(&ws, &[&bob()]).await;
    let (ana_cookie, _) = open_editor(&s, &ws, &ana()).await;
    let (bob_cookie, _) = open_editor(&s, &ws, &bob()).await;

    // Each cookie reaches its own person's editor, with who and where in headers, among other cookies.
    let reached = check(&s, Some(&ana_cookie), &ws).await;
    assert_eq!(reached.status, 200, "{}", reached.text());
    assert_eq!(reached.header("x-loamz-person"), "ana");
    assert_eq!(reached.header("x-loamz-workspace"), ws);
    assert_eq!(
        reached.header("x-loamz-editor"),
        FakeEditorHost::upstream("ana")
    );
    assert_eq!(reached.header("cache-control"), "no-store");
    let theirs = check(&s, Some(&bob_cookie), &ws).await;
    assert_eq!(theirs.header("x-loamz-person"), "bob");
    assert_eq!(
        theirs.header("x-loamz-editor"),
        FakeEditorHost::upstream("bob")
    );

    // No cookie, a made-up one, an empty one: 401.
    let site = format!("w-{ws}.data.test");
    assert_eq!(check(&s, None, &ws).await.status, 401);
    assert_eq!(check(&s, Some("is_made_up"), &ws).await.status, 401);
    assert_eq!(check_raw(&s, Some("loamz_ide="), &site).await.status, 401);

    // A cookie works on its own workspace's site only: another workspace's site, a site with no workspace in it, or none: 404.
    assert_eq!(check(&s, Some(&ana_cookie), &other).await.status, 404);
    assert_eq!(
        check(&s, Some(&ana_cookie), "not-a-workspace").await.status,
        404
    );
    let bare = format!("loamz_ide={ana_cookie}");
    assert_eq!(check_raw(&s, Some(&bare), "data.test").await.status, 404);
    // The site may carry a port, upper case letters, or come first among several hosts.
    for host in [
        format!("W-{}.data.test:5180", ws.to_uppercase()),
        format!("w-{ws}.localhost:5180, proxy.internal"),
    ] {
        assert_eq!(
            check_raw(&s, Some(&bare), &host).await.status,
            200,
            "{host}"
        );
    }

    // Every pass records that the editor was in use.
    let seen = "SELECT last_seen_ms FROM editor_sessions WHERE person = $1";
    run(
        &s,
        "UPDATE editor_sessions SET last_seen_ms = 1 WHERE person = 'ana'",
    )
    .await;
    let before: i64 = sqlx::query_scalar(seen)
        .bind("ana")
        .fetch_one(s.app.db.pool())
        .await
        .unwrap();
    assert_eq!(before, 1);
    assert_eq!(check(&s, Some(&ana_cookie), &ws).await.status, 200);
    let after: i64 = sqlx::query_scalar(seen)
        .bind("ana")
        .fetch_one(s.app.db.pool())
        .await
        .unwrap();
    assert!(after > 1);

    // A session that has run out is over.
    run(
        &s,
        "UPDATE editor_sessions SET expires_ms = 1 WHERE person = 'bob'",
    )
    .await;
    assert_eq!(check(&s, Some(&bob_cookie), &ws).await.status, 401);
    run(
        &s,
        "UPDATE editor_tokens SET expires_ms = 1 WHERE token_hash <> ''",
    )
    .await;

    // An editor that is still starting is not handed to the browser yet.
    *s.editors.slow.lock().unwrap() = true;
    let waiting = s.post(&session_url(&ws), &bob(), json!({})).await;
    assert_eq!(waiting.json()["state"], "starting");
    let again = cookie_of(&waiting);
    assert_eq!(check(&s, Some(&again), &ws).await.status, 503);
    *s.editors.slow.lock().unwrap() = false;
    let ready = s.post(&session_url(&ws), &bob(), json!({})).await;
    assert_eq!(ready.json()["state"], "running");
    assert_eq!(check(&s, Some(&cookie_of(&ready)), &ws).await.status, 200);
}
both!(the_proxy_check_lets_only_the_right_cookie_through_on_its_own_site);

async fn leaving_the_workspace_or_stopping_ends_the_editor_and_its_token(s: Server) {
    let ws = s.acme().await;
    s.assign(&ws, &[&bob(), &cy()]).await;
    let (bob_cookie, bob_token) = open_editor(&s, &ws, &bob()).await;
    let (cy_cookie, cy_token) = open_editor(&s, &ws, &cy()).await;
    assert_eq!(check(&s, Some(&bob_cookie), &ws).await.status, 200);

    // An admin unassigns Bob: his editor is stopped, his cookie and token die in the same moment.
    let gone = s
        .delete(&format!("/api/v1/workspaces/{ws}/members/user:bob"), &ana())
        .await;
    assert_eq!(gone.status, 204, "{}", gone.text());
    assert_eq!(check(&s, Some(&bob_cookie), &ws).await.status, 401);
    assert_eq!(
        as_editor(&s, &bob_token, "GET", "/api/v1/me", None)
            .await
            .status,
        401
    );
    assert!(
        s.editors
            .stopped
            .lock()
            .unwrap()
            .contains(&("bob".into(), ws.clone()))
    );
    let sessions_of = "SELECT COUNT(*) FROM editor_sessions WHERE person = $1";
    assert_eq!(count(&s, sessions_of, "bob").await, 0);
    assert!(
        actions(&s)
            .await
            .iter()
            .any(|a| a == "workspace.editor.stop")
    );

    // A person who lost their place some other way is found out at the next check, and the session ends.
    run(
        &s,
        "DELETE FROM workspace_members WHERE principal = 'user:cy'",
    )
    .await;
    assert_eq!(check(&s, Some(&cy_cookie), &ws).await.status, 401);
    assert_eq!(count(&s, sessions_of, "cy").await, 0);
    assert_eq!(
        as_editor(&s, &cy_token, "GET", "/api/v1/me", None)
            .await
            .status,
        401
    );

    // The person can stop their own: the cookie is cleared, the host is told, and doing it twice is fine.
    let (ana_cookie, ana_token) = open_editor(&s, &ws, &ana()).await;
    let stopped = s.delete(&session_url(&ws), &ana()).await;
    assert_eq!(stopped.status, 204);
    assert!(stopped.header("set-cookie").contains("Max-Age=0"));
    assert_eq!(check(&s, Some(&ana_cookie), &ws).await.status, 401);
    assert_eq!(
        as_editor(&s, &ana_token, "GET", "/api/v1/me", None)
            .await
            .status,
        401
    );
    assert_eq!(s.delete(&session_url(&ws), &ana()).await.status, 204);
    assert_eq!(s.delete(&session_url(&ws), &cy()).await.status, 404);

    // A deleted workspace takes its sessions with it.
    let spare = s.workspace(&ana(), ACME, "Spare").await;
    let _ = open_editor(&s, &spare, &ana()).await;
    let removed = s
        .delete(&format!("/api/v1/workspaces/{spare}"), &ana())
        .await;
    assert_eq!(removed.status, 204, "{}", removed.text());
    let in_ws = "SELECT COUNT(*) FROM editor_sessions WHERE workspace_id = $1";
    assert_eq!(count(&s, in_ws, &spare).await, 0);
}
both!(leaving_the_workspace_or_stopping_ends_the_editor_and_its_token);

async fn an_editor_token_is_the_person_in_one_workspace_and_cannot_change_access(s: Server) {
    let ws = s.acme().await;
    let other = s.workspace(&ana(), ACME, "Second").await;
    s.assign(&ws, &[&bob()]).await;
    let catalog = s.make(&ws, &ana(), "catalog", "", "code").await;
    let (_, token) = open_editor(&s, &ws, &ana()).await;

    // It is the person, in the workspace it was made for: the same data, and the person's own name.
    let me = as_editor(&s, &token, "GET", "/api/v1/me", None).await;
    assert_eq!(me.status, 200, "{}", me.text());
    assert_eq!(me.json()["subject"], "ana");
    let here = as_editor(&s, &token, "GET", &format!("/api/v1/workspaces/{ws}"), None).await;
    assert_eq!(here.status, 200, "{}", here.text());
    let seen = as_editor(
        &s,
        &token,
        "GET",
        &format!("/api/v1/workspaces/{ws}/securables"),
        None,
    )
    .await;
    assert_eq!(seen.status, 200, "{}", seen.text());
    assert!(
        seen.json()["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["id"] == catalog.as_str()),
        "{}",
        seen.text()
    );

    // And it opens no other workspace: that address does not exist for it, though Ana owns it.
    for path in [
        format!("/api/v1/workspaces/{other}"),
        format!("/api/v1/workspaces/{other}/securables"),
        format!("/api/v1/workspaces/{other}/mlflow/version"),
    ] {
        assert_eq!(
            as_editor(&s, &token, "GET", &path, None).await.status,
            404,
            "{path}"
        );
    }

    // It reaches the MLflow gateway and the OpenTelemetry endpoint of its own workspace like the person does: past sign-in (no 401)
    // and into the gateway, which here has no MLflow behind it.
    let tracking = as_editor(
        &s,
        &token,
        "GET",
        &format!("/api/v1/workspaces/{ws}/mlflow/version"),
        None,
    )
    .await;
    assert_eq!(tracking.status, 503, "{}", tracking.text());
    let spans = s
        .send_with_headers(
            "POST",
            &format!("/api/v1/workspaces/{ws}/mlflow/v1/traces"),
            Some(&token),
            Body::empty(),
            &[("content-type", "application/x-protobuf")],
        )
        .await;
    assert_eq!(spans.status, 400, "{}", spans.text());

    // It can never change who may do what, make tokens, or manage the account, though Ana can do each from her browser.
    let attempts: Vec<(&str, String, Value)> = vec![
        (
            "PUT",
            format!("/api/v1/workspaces/{ws}/securables/{catalog}/grants"),
            json!({"principal": "user:bob", "role": "reader"}),
        ),
        (
            "PUT",
            format!("/api/v1/workspaces/{ws}/members"),
            json!({"principal": "user:cy", "role": "user"}),
        ),
        (
            "PUT",
            format!("/api/v1/workspaces/{ws}/entitlements"),
            json!({"principal": "user:bob", "entitlement": "sql"}),
        ),
        ("POST", session_url(&ws), json!({})),
        (
            "POST",
            format!("/api/v1/workspaces/{ws}/service-principals"),
            json!({"name": "bot"}),
        ),
        (
            "POST",
            format!("/api/v1/orgs/{ACME}/people"),
            json!({"email": "new@acme.test", "name": "New Person"}),
        ),
    ];
    for (method, path, body) in &attempts {
        let refused = as_editor(&s, &token, method, path, Some(body.clone())).await;
        assert_eq!(refused.status, 403, "{method} {path}: {}", refused.text());
    }
    let unassign = format!("/api/v1/workspaces/{ws}/members/user:bob");
    let removed = as_editor(&s, &token, "DELETE", &unassign, None).await;
    assert_eq!(removed.status, 403, "{}", removed.text());
    // Nothing changed behind the refusals, and Ana's own browser can do the first of them.
    let members = "SELECT COUNT(*) FROM workspace_members WHERE workspace_id = $1";
    assert_eq!(count(&s, members, &ws).await, 2);
    let own = s
        .put(
            &format!("/api/v1/workspaces/{ws}/securables/{catalog}/grants"),
            &ana(),
            json!({"principal": "user:bob", "role": "reader"}),
        )
        .await;
    assert_eq!(own.status, 204, "{}", own.text());

    // A token that has ended, or one that was never made, is no one.
    run(
        &s,
        "UPDATE editor_tokens SET expires_ms = 1 WHERE token_hash <> ''",
    )
    .await;
    assert_eq!(
        as_editor(&s, &token, "GET", "/api/v1/me", None)
            .await
            .status,
        401
    );
    assert_eq!(
        as_editor(&s, "et_notatoken", "GET", "/api/v1/me", None)
            .await
            .status,
        401
    );
}
both!(an_editor_token_is_the_person_in_one_workspace_and_cannot_change_access);

fn git_url(ws: &str, rest: &str) -> String {
    format!("/api/v1/workspaces/{ws}/git-credentials{rest}")
}

async fn a_git_token_is_the_persons_own_kept_in_the_vault_and_given_only_to_their_editor(
    s: Server,
) {
    let ws = s.acme().await;
    s.assign(&ws, &[&bob()]).await;
    let secret = "ghp_CANARY_TOKEN_1";

    // Ana saves a token for an allowed host; another host is refused.
    let r = s
        .put(
            &git_url(&ws, "/github.com"),
            &ana(),
            json!({"username": "ana-dev", "token": secret}),
        )
        .await;
    assert_eq!(r.status, 204, "{}", r.text());
    let r = s
        .put(
            &git_url(&ws, "/example.com"),
            &ana(),
            json!({"username": "a", "token": "t"}),
        )
        .await;
    assert_eq!(r.status, 400, "{}", r.text());
    let r = s
        .put(
            &git_url(&ws, "/github.com"),
            &ana(),
            json!({"username": "", "token": "t"}),
        )
        .await;
    assert_eq!(r.status, 400);

    // She sees the host and her user name, never the token; Bob sees nothing of hers; an outsider finds nothing.
    let mine = s.get(&git_url(&ws, ""), &ana()).await;
    assert_eq!(mine.status, 200);
    assert!(!mine.text().contains(secret));
    assert_eq!(mine.json()["items"][0]["host"], "github.com");
    assert_eq!(mine.json()["items"][0]["username"], "ana-dev");
    assert_eq!(
        s.get(&git_url(&ws, ""), &bob()).await.json()["items"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
    assert_eq!(s.get(&git_url(&ws, ""), &cy()).await.status, 404);
    // Nothing in the database holds the token.
    let held: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM git_credentials WHERE username = $1 OR secret_path = $1 OR host = $1",
    )
    .bind(secret)
    .fetch_one(s.app.db.pool())
    .await
    .unwrap();
    assert_eq!(held, 0);

    // Her own session cannot read the token back; her editor can, and can neither save nor remove one.
    assert_eq!(
        s.get(&git_url(&ws, "/github.com/secret"), &bob())
            .await
            .status,
        404
    );
    let (_, ana_token) = open_editor(&s, &ws, &ana()).await;
    let got = as_editor(
        &s,
        &ana_token,
        "GET",
        &git_url(&ws, "/github.com/secret"),
        None,
    )
    .await;
    assert_eq!(got.status, 200, "{}", got.text());
    assert_eq!(got.json()["username"], "ana-dev");
    assert_eq!(got.json()["token"], secret);
    let put = as_editor(
        &s,
        &ana_token,
        "PUT",
        &git_url(&ws, "/github.com"),
        Some(json!({"username": "x", "token": "y"})),
    )
    .await;
    assert_eq!(put.status, 404);
    assert_eq!(
        as_editor(&s, &ana_token, "DELETE", &git_url(&ws, "/github.com"), None)
            .await
            .status,
        404
    );
    // Bob's editor finds no token of Ana's.
    let (_, bob_token) = open_editor(&s, &ws, &bob()).await;
    assert_eq!(
        as_editor(
            &s,
            &bob_token,
            "GET",
            &git_url(&ws, "/github.com/secret"),
            None
        )
        .await
        .status,
        404
    );

    // A new token replaces the old; removing it ends it.
    let r = s
        .put(
            &git_url(&ws, "/github.com"),
            &ana(),
            json!({"username": "ana-dev", "token": "ghp_CANARY_TOKEN_2"}),
        )
        .await;
    assert_eq!(r.status, 204);
    let got = as_editor(
        &s,
        &ana_token,
        "GET",
        &git_url(&ws, "/github.com/secret"),
        None,
    )
    .await;
    assert_eq!(got.json()["token"], "ghp_CANARY_TOKEN_2");
    assert_eq!(
        s.delete(&git_url(&ws, "/github.com"), &ana()).await.status,
        204
    );
    assert_eq!(
        as_editor(
            &s,
            &ana_token,
            "GET",
            &git_url(&ws, "/github.com/secret"),
            None
        )
        .await
        .status,
        404
    );
    assert_eq!(
        s.delete(&git_url(&ws, "/github.com"), &ana()).await.status,
        404
    );

    let log = actions(&s).await;
    for a in [
        "workspace.git-credential.save",
        "workspace.git-credential.use",
        "workspace.git-credential.remove",
    ] {
        assert!(log.iter().any(|x| x == a), "{a} not in {log:?}");
    }
    assert!(!format!("{log:?}").contains(secret));
}
both!(a_git_token_is_the_persons_own_kept_in_the_vault_and_given_only_to_their_editor);
