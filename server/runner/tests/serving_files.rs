//! The model's files, downloaded from a real HTTP server that follows the Data server's contract
//! (`GET /api/v1/agent/serve/{run}/files` and `/files/{path}`, with the agent's own secret).

#![allow(clippy::unwrap_used)]

mod support;

use std::os::unix::fs::PermissionsExt;

use loamz_runner::serve::files::Files;
use serde_json::json;
use support::{Request, Response, serve};

const BASE: &str = "/api/v1/agent/serve/run1/files";

/// The server's side: the listing it gives and the bytes of each file, only for the right secret.
#[allow(clippy::unused_async)]
async fn answer(
    request: Request,
    listing: serde_json::Value,
    served: &[(&str, &[u8])],
) -> Response {
    if request.authorization.as_deref() != Some("Bearer agt_secret") {
        return Response::empty(401);
    }
    if request.path == BASE {
        return Response::json(200, &listing);
    }
    let name = request
        .path
        .strip_prefix(&format!("{BASE}/"))
        .unwrap_or_default();
    let name = name.replace("%20", " ");
    served
        .iter()
        .find(|(path, _)| *path == name)
        .map_or_else(|| Response::empty(404), |(_, bytes)| Response::bytes(bytes))
}

fn files(base: String, secret: &str) -> Files {
    Files {
        http: reqwest::Client::new(),
        base,
        run: "run1".into(),
        secret: secret.into(),
    }
}

fn folder(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("loamz-files-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

#[tokio::test]
async fn the_listed_files_are_downloaded_read_only_and_the_secret_is_checked() {
    let listing = json!({"version": "3", "logged_model": "m-1", "files": [
        {"path": "MLmodel", "size": 5}, {"path": "sub dir/model.pkl", "size": 4},
    ]});
    let base = serve(move |request| {
        answer(
            request,
            listing.clone(),
            &[
                ("MLmodel", b"hello"),
                ("sub dir/model.pkl", b"\x00\x01\x02\x03"),
            ],
        )
    })
    .await;
    let dir = folder("ok");
    assert_eq!(
        files(base.clone(), "agt_secret").fetch(&dir).await.unwrap(),
        2
    );
    assert_eq!(std::fs::read(dir.join("MLmodel")).unwrap(), b"hello");
    assert_eq!(
        std::fs::read(dir.join("sub dir/model.pkl")).unwrap(),
        [0, 1, 2, 3]
    );
    assert_eq!(
        std::fs::metadata(dir.join("MLmodel"))
            .unwrap()
            .permissions()
            .mode()
            & 0o222,
        0,
        "read-only"
    );
    // Another secret is the server's 401, and nothing is written.
    let other = folder("denied");
    assert!(files(base, "agt_other").fetch(&other).await.is_err());
    assert!(!other.exists());
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn unsafe_paths_and_wrong_sizes_are_refused() {
    for (name, listing, served) in [
        (
            "dotdot",
            json!({"files": [{"path": "../evil", "size": 1}]}),
            vec![("../evil", &b"x"[..])],
        ),
        (
            "absolute",
            json!({"files": [{"path": "/etc/cron.d/x", "size": 1}]}),
            vec![],
        ),
        (
            "twice",
            json!({"files": [{"path": "a", "size": 1}, {"path": "a", "size": 1}]}),
            vec![("a", &b"x"[..])],
        ),
        (
            "huge",
            json!({"files": [{"path": "a", "size": 5_000_000_000_u64}]}),
            vec![],
        ),
        (
            "longer",
            json!({"files": [{"path": "a", "size": 1}]}),
            vec![("a", &b"xyz"[..])],
        ),
        (
            "shorter",
            json!({"files": [{"path": "a", "size": 9}]}),
            vec![("a", &b"xyz"[..])],
        ),
        (
            "missing",
            json!({"files": [{"path": "a", "size": 1}]}),
            vec![],
        ),
        ("nonlisting", json!({"nothing": true}), vec![]),
    ] {
        let base = serve(move |request| {
            let (listing, served) = (listing.clone(), served.clone());
            async move { answer(request, listing, &served).await }
        })
        .await;
        let dir = folder(name);
        let error = files(base, "agt_secret").fetch(&dir).await.unwrap_err();
        assert!(!error.is_empty(), "{name}");
        // Nothing was written outside the run's own folder.
        assert!(!dir.parent().unwrap().join("evil").exists(), "{name}");
        let _ = std::fs::remove_dir_all(dir);
    }
}
