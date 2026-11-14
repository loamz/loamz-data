//! `WebDAV` over volumes and the reserved `workspace` catalog (proposal 0010), on `SQLite` and `Postgres`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::too_many_lines)]

use super::common;

use super::common::{Reply, Server, Who, ana, bob, cy, fresh_db, server, server_with, token};
use axum::body::Body;
use loamz_data_server::{governance::lifecycle::service::run_once, kernel::now_ms};
use serde_json::json;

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

fn base(ws: &str) -> String {
    format!("/api/v1/workspaces/{ws}/dav")
}

async fn dav(
    s: &Server,
    who: &Who,
    method: &str,
    ws: &str,
    path: &str,
    body: &[u8],
    extra: &[(&str, &str)],
) -> Reply {
    s.send_with_headers(
        method,
        &format!("{}/{path}", base(ws)),
        Some(&token(who)),
        Body::from(body.to_vec()),
        extra,
    )
    .await
}

fn destination(ws: &str, path: &str) -> String {
    format!("http://localhost{}/{path}", base(ws))
}

/// Where the caller's places are: `(shared id, home id, home full name)`.
async fn places(s: &Server, ws: &str, who: &Who) -> (String, String, String) {
    let r = s
        .put(
            &format!("/api/v1/workspaces/{ws}/workspace-files"),
            who,
            json!({}),
        )
        .await;
    assert_eq!(r.status, 200, "{}", r.text());
    let j = r.json();
    (
        j["shared"]["id"].as_str().unwrap().to_owned(),
        j["home"]["id"].as_str().unwrap().to_owned(),
        j["home"]["path"].as_str().unwrap().to_owned(),
    )
}

async fn workspace_with_people(s: &Server) -> String {
    let ws = s.acme().await;
    s.assign(&ws, &[&bob(), &cy()]).await;
    ws
}

async fn shared_and_home_are_the_same_files_the_file_api_has(s: Server) {
    let ws = workspace_with_people(&s).await;
    let (shared, home, home_name) = places(&s, &ws, &ana()).await;
    assert!(
        home_name.starts_with("workspace.files.home_"),
        "{home_name}"
    );

    // Written over WebDAV, read through the file API.
    let put = dav(
        &s,
        &ana(),
        "PUT",
        &ws,
        "shared/common/clean.py",
        b"x = 1\n",
        &[],
    )
    .await;
    assert_eq!(put.status, 201, "{}", put.text());
    let got = s.download(&ws, &shared, "common/clean.py", &ana()).await;
    assert_eq!((got.status, got.bytes.as_slice()), (200, &b"x = 1\n"[..]));
    // Written through the file API, read over WebDAV (by alias and by full name).
    assert_eq!(
        s.upload(&ws, &home, "notes/today.md", &ana(), b"hi")
            .await
            .status,
        201
    );
    let got = dav(&s, &ana(), "GET", &ws, "home/notes/today.md", b"", &[]).await;
    assert_eq!((got.status, got.bytes.as_slice()), (200, &b"hi"[..]));
    assert_eq!(got.content_type, "application/octet-stream");
    let by_name = dav(
        &s,
        &ana(),
        "GET",
        &ws,
        &format!("{home_name}/notes/today.md"),
        b"",
        &[],
    )
    .await;
    assert_eq!(by_name.status, 200);
    let head = dav(&s, &ana(), "HEAD", &ws, "home/notes/today.md", b"", &[]).await;
    assert_eq!((head.status, head.bytes.len()), (200, 0));

    // Listing: the root names the volumes; a folder names what is in it; a file says how big it is.
    let root = dav(&s, &ana(), "PROPFIND", &ws, "", b"", &[("depth", "1")]).await;
    assert_eq!(root.status, 207, "{}", root.text());
    let text = root.text();
    assert!(text.contains(&format!("{}/shared/", base(&ws))), "{text}");
    assert!(text.contains(&format!("{}/home/", base(&ws))), "{text}");
    assert!(
        !text.contains("workspace.files"),
        "the reserved catalog is reached by its aliases: {text}"
    );
    let shared_dir = dav(
        &s,
        &ana(),
        "PROPFIND",
        &ws,
        "shared/",
        b"",
        &[("depth", "1")],
    )
    .await;
    assert!(
        shared_dir.text().contains("/shared/common/</D:href>"),
        "{}",
        shared_dir.text()
    );
    let common_dir = dav(
        &s,
        &ana(),
        "PROPFIND",
        &ws,
        "shared/common",
        b"",
        &[("depth", "1")],
    )
    .await;
    let text = common_dir.text();
    assert!(
        text.contains("<D:getcontentlength>6</D:getcontentlength>"),
        "{text}"
    );
    assert!(text.contains("/shared/common/clean.py</D:href>"), "{text}");
    let one = dav(
        &s,
        &ana(),
        "PROPFIND",
        &ws,
        "shared/common/clean.py",
        b"",
        &[("depth", "0")],
    )
    .await;
    assert!(one.text().contains("<D:resourcetype/>"), "{}", one.text());
    assert_eq!(
        dav(&s, &ana(), "PROPFIND", &ws, "shared/nothing", b"", &[])
            .await
            .status,
        404
    );

    let options = dav(&s, &ana(), "OPTIONS", &ws, "shared/", b"", &[]).await;
    assert_eq!(options.status, 200);

    // A member is given the shared volume without asking for it, and writes to it.
    let put = dav(&s, &bob(), "PUT", &ws, "shared/from_bob.txt", b"bob", &[]).await;
    assert_eq!(put.status, 201, "{}", put.text());
    let seen = dav(&s, &cy(), "GET", &ws, "shared/from_bob.txt", b"", &[]).await;
    assert_eq!((seen.status, seen.bytes.as_slice()), (200, &b"bob"[..]));
}
both!(shared_and_home_are_the_same_files_the_file_api_has);

async fn rename_copy_and_delete(s: Server) {
    let ws = workspace_with_people(&s).await;
    let who = bob();
    for (p, body) in [
        ("a.txt", "A"),
        ("dir/one.py", "1"),
        ("dir/sub/two.py", "22"),
    ] {
        assert_eq!(
            dav(
                &s,
                &who,
                "PUT",
                &ws,
                &format!("shared/{p}"),
                body.as_bytes(),
                &[]
            )
            .await
            .status,
            201
        );
    }
    // Rename a file.
    let moved = dav(
        &s,
        &who,
        "MOVE",
        &ws,
        "shared/a.txt",
        b"",
        &[("destination", &destination(&ws, "shared/b.txt"))],
    )
    .await;
    assert_eq!(moved.status, 201, "{}", moved.text());
    assert_eq!(
        dav(&s, &who, "GET", &ws, "shared/a.txt", b"", &[])
            .await
            .status,
        404
    );
    assert_eq!(
        dav(&s, &who, "GET", &ws, "shared/b.txt", b"", &[])
            .await
            .bytes,
        b"A"
    );
    // A copy over something that is there is refused when asked not to overwrite, and replaces it otherwise.
    let refused = dav(
        &s,
        &who,
        "COPY",
        &ws,
        "shared/dir/one.py",
        b"",
        &[
            ("destination", &destination(&ws, "shared/b.txt")),
            ("overwrite", "F"),
        ],
    )
    .await;
    assert_eq!(refused.status, 412);
    assert_eq!(
        dav(&s, &who, "GET", &ws, "shared/b.txt", b"", &[])
            .await
            .bytes,
        b"A"
    );
    let replaced = dav(
        &s,
        &who,
        "COPY",
        &ws,
        "shared/dir/one.py",
        b"",
        &[("destination", &destination(&ws, "shared/b.txt"))],
    )
    .await;
    assert_eq!(replaced.status, 204);
    assert_eq!(
        dav(&s, &who, "GET", &ws, "shared/b.txt", b"", &[])
            .await
            .bytes,
        b"1"
    );
    // A folder moves with what is in it, into the home volume as well.
    let folder = dav(
        &s,
        &who,
        "MOVE",
        &ws,
        "shared/dir",
        b"",
        &[("destination", &destination(&ws, "home/moved"))],
    )
    .await;
    assert_eq!(folder.status, 201, "{}", folder.text());
    assert_eq!(
        dav(&s, &who, "GET", &ws, "home/moved/sub/two.py", b"", &[])
            .await
            .bytes,
        b"22"
    );
    assert_eq!(
        dav(&s, &who, "GET", &ws, "shared/dir/one.py", b"", &[])
            .await
            .status,
        404
    );
    // Into itself: refused.
    let inside = dav(
        &s,
        &who,
        "MOVE",
        &ws,
        "home/moved",
        b"",
        &[("destination", &destination(&ws, "home/moved/deeper"))],
    )
    .await;
    assert_eq!(inside.status, 403);
    // Outside this workspace's files: refused.
    let outside = dav(
        &s,
        &who,
        "COPY",
        &ws,
        "home/moved/one.py",
        b"",
        &[("destination", "http://localhost/elsewhere/x")],
    )
    .await;
    assert_eq!(outside.status, 400, "{}", outside.text());
    // Delete a file, then a folder with everything under it.
    assert_eq!(
        dav(&s, &who, "DELETE", &ws, "shared/b.txt", b"", &[])
            .await
            .status,
        204
    );
    assert_eq!(
        dav(&s, &who, "DELETE", &ws, "home/moved", b"", &[])
            .await
            .status,
        204
    );
    assert_eq!(
        dav(&s, &who, "PROPFIND", &ws, "home/moved", b"", &[])
            .await
            .status,
        404
    );
    assert_eq!(
        dav(&s, &who, "DELETE", &ws, "home/moved", b"", &[])
            .await
            .status,
        404
    );
    // A volume is never deleted from here; a new folder is accepted but holds nothing until a file is put in it.
    assert_eq!(
        dav(&s, &who, "DELETE", &ws, "shared", b"", &[])
            .await
            .status,
        403
    );
    assert_eq!(
        dav(&s, &who, "MKCOL", &ws, "shared/newdir", b"", &[])
            .await
            .status,
        201
    );
    assert_eq!(
        dav(&s, &who, "PUT", &ws, "shared/newdir/f.txt", b"f", &[])
            .await
            .status,
        201
    );
    assert_eq!(
        dav(
            &s,
            &who,
            "PROPFIND",
            &ws,
            "shared/newdir",
            b"",
            &[("depth", "0")]
        )
        .await
        .status,
        207
    );
}
both!(rename_copy_and_delete);

async fn a_reader_cannot_write_and_what_is_hidden_is_not_found(s: Server) {
    let ws = workspace_with_people(&s).await;
    let catalog = s.make(&ws, &ana(), "catalog", "", "nyc").await;
    let schema = s.make(&ws, &ana(), "schema", &catalog, "main").await;
    let volume = s.make(&ws, &ana(), "volume", &schema, "uploads").await;
    assert_eq!(
        s.upload(&ws, &volume, "f.txt", &ana(), b"data")
            .await
            .status,
        201
    );
    s.grant(&ws, &ana(), &schema, &bob().id(), "reader").await;
    s.grant(&ws, &ana(), &catalog, &bob().id(), "reader").await;

    // Bob reads it by its full name, and sees it listed.
    let read = dav(&s, &bob(), "GET", &ws, "nyc.main.uploads/f.txt", b"", &[]).await;
    assert_eq!((read.status, read.bytes.as_slice()), (200, &b"data"[..]));
    let root = dav(&s, &bob(), "PROPFIND", &ws, "", b"", &[("depth", "1")]).await;
    assert!(root.text().contains("nyc.main.uploads"), "{}", root.text());
    // But reading is all: refused the way the file API refuses.
    assert_eq!(
        dav(&s, &bob(), "PUT", &ws, "nyc.main.uploads/g.txt", b"no", &[])
            .await
            .status,
        403
    );
    assert_eq!(
        s.upload(&ws, &volume, "g.txt", &bob(), b"no").await.status,
        403
    );
    assert_eq!(
        dav(
            &s,
            &bob(),
            "DELETE",
            &ws,
            "nyc.main.uploads/f.txt",
            b"",
            &[]
        )
        .await
        .status,
        403
    );
    assert_eq!(
        dav(&s, &bob(), "MKCOL", &ws, "nyc.main.uploads/d", b"", &[])
            .await
            .status,
        403
    );
    let copy = dav(
        &s,
        &bob(),
        "COPY",
        &ws,
        "nyc.main.uploads/f.txt",
        b"",
        &[("destination", &destination(&ws, "nyc.main.uploads/h.txt"))],
    )
    .await;
    assert_eq!(copy.status, 403);
    // Copying it into his own home is fine: he may read it.
    let copy = dav(
        &s,
        &bob(),
        "COPY",
        &ws,
        "nyc.main.uploads/f.txt",
        b"",
        &[("destination", &destination(&ws, "home/f.txt"))],
    )
    .await;
    assert_eq!(copy.status, 201, "{}", copy.text());
    // Cy was given nothing: the volume is not there for him.
    assert_eq!(
        dav(&s, &cy(), "GET", &ws, "nyc.main.uploads/f.txt", b"", &[])
            .await
            .status,
        404
    );
    assert_eq!(
        dav(&s, &cy(), "PROPFIND", &ws, "nyc.main.uploads/", b"", &[])
            .await
            .status,
        404
    );
    let root = dav(&s, &cy(), "PROPFIND", &ws, "", b"", &[("depth", "1")]).await;
    assert!(!root.text().contains("nyc.main.uploads"), "{}", root.text());
    // A volume that is not one, or a name that is not a name.
    assert_eq!(
        dav(&s, &ana(), "GET", &ws, "nyc.main/f.txt", b"", &[])
            .await
            .status,
        400
    );
    assert_eq!(
        dav(&s, &ana(), "GET", &ws, "nyc.main.nope/f.txt", b"", &[])
            .await
            .status,
        404
    );
    // Someone outside the workspace, no token, a job's token.
    let outsider = common::zed();
    assert_eq!(
        dav(&s, &outsider, "GET", &ws, "shared/x", b"", &[])
            .await
            .status,
        404
    );
    let bare = s
        .send(
            "GET",
            &format!("{}/shared/x", base(&ws)),
            None,
            Body::empty(),
        )
        .await;
    assert_eq!(bare.status, 401);
    let job = s
        .send(
            "GET",
            &format!("{}/shared/x", base(&ws)),
            Some("jt_notarealtoken"),
            Body::empty(),
        )
        .await;
    assert_eq!(job.status, 401, "{}", job.text());
}
both!(a_reader_cannot_write_and_what_is_hidden_is_not_found);

async fn a_home_is_its_owners_and_the_reserved_catalog_is_kept(s: Server) {
    let ws = workspace_with_people(&s).await;
    let (_, bob_home, bob_home_name) = places(&s, &ws, &bob()).await;
    let (shared, _, cy_home_name) = places(&s, &ws, &cy()).await;
    assert_ne!(bob_home_name, cy_home_name);
    assert_eq!(
        dav(&s, &bob(), "PUT", &ws, "home/secret.txt", b"bob's", &[])
            .await
            .status,
        201
    );
    // Cy does not see Bob's home, by name or any other way: it is not there for him.
    let by_name = dav(
        &s,
        &cy(),
        "GET",
        &ws,
        &format!("{bob_home_name}/secret.txt"),
        b"",
        &[],
    )
    .await;
    assert_eq!(by_name.status, 404, "{}", by_name.text());
    assert_eq!(
        dav(
            &s,
            &cy(),
            "PROPFIND",
            &ws,
            &format!("{bob_home_name}/"),
            b"",
            &[]
        )
        .await
        .status,
        404
    );
    assert_eq!(
        dav(
            &s,
            &cy(),
            "PUT",
            &ws,
            &format!("{bob_home_name}/x"),
            b"x",
            &[]
        )
        .await
        .status,
        404
    );
    assert_eq!(
        s.download(&ws, &bob_home, "secret.txt", &cy()).await.status,
        404
    );
    // And "home" is each person's own.
    assert_eq!(
        dav(&s, &cy(), "GET", &ws, "home/secret.txt", b"", &[])
            .await
            .status,
        404
    );
    let cy_view = dav(&s, &cy(), "PROPFIND", &ws, "", b"", &[("depth", "1")]).await;
    assert!(!cy_view.text().contains("home_"), "{}", cy_view.text());

    // The reserved catalog: nobody makes, hands over or drops it, or anything in it.
    let securables = format!("/api/v1/workspaces/{ws}/securables");
    let make = s
        .post(
            &securables,
            &ana(),
            json!({"kind": "catalog", "parent_id": "", "name": "workspace"}),
        )
        .await;
    assert_eq!(make.status, 409, "{}", make.text());
    let catalogs = s.get(&securables, &ana()).await.json();
    let catalog = catalogs["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == "workspace")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let schemas = s
        .get(&format!("{securables}?parent_id={catalog}"), &ana())
        .await
        .json();
    let schema = schemas["items"][0]["id"].as_str().unwrap().to_owned();
    for target in [&catalog, &schema, &shared, &bob_home] {
        let drop = s.delete(&format!("{securables}/{target}"), &ana()).await;
        assert_eq!(drop.status, 409, "dropping {target}: {}", drop.text());
        let hand = s
            .put(
                &format!("{securables}/{target}/owner"),
                &ana(),
                json!({"owner": bob().id()}),
            )
            .await;
        assert_eq!(hand.status, 409, "handing over {target}: {}", hand.text());
    }
    // Bob owns his home and may not drop it either.
    assert_eq!(
        s.delete(&format!("{securables}/{bob_home}"), &bob())
            .await
            .status,
        409
    );
    let inside = s
        .post(
            &securables,
            &ana(),
            json!({"kind": "volume", "parent_id": schema, "name": "extra"}),
        )
        .await;
    assert_eq!(inside.status, 409, "{}", inside.text());
    let sub = s
        .post(
            &securables,
            &ana(),
            json!({"kind": "schema", "parent_id": catalog, "name": "more"}),
        )
        .await;
    assert_eq!(sub.status, 409, "{}", sub.text());
    let by_bob = s
        .post(
            &securables,
            &bob(),
            json!({"kind": "volume", "parent_id": schema, "name": "mine"}),
        )
        .await;
    assert!(by_bob.status >= 400, "{}", by_bob.text());
    // It does not count against deleting the workspace, and none of the above changed anything.
    assert_eq!(
        dav(&s, &bob(), "GET", &ws, "home/secret.txt", b"", &[])
            .await
            .bytes,
        b"bob's"
    );
}
both!(a_home_is_its_owners_and_the_reserved_catalog_is_kept);

async fn the_reserved_catalog_goes_with_its_workspace(s: Server) {
    let _ = s.acme().await;
    let ws = s.workspace(&ana(), common::ACME, "Scratch").await;
    let (shared, _, _) = places(&s, &ws, &ana()).await;
    assert_eq!(
        dav(&s, &ana(), "PUT", &ws, "shared/a.txt", b"a", &[])
            .await
            .status,
        201
    );
    let gone = s.delete(&format!("/api/v1/workspaces/{ws}"), &ana()).await;
    assert_eq!(gone.status, 204, "{}", gone.text());
    // The task that drops it runs, and nothing of it is left.
    let mut t = now_ms();
    for _ in 0..6 {
        t += 60_000;
        run_once(&s.app, t).await.unwrap();
    }
    let left: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM securables WHERE workspace_id = $1")
        .bind(&ws)
        .fetch_one(s.app.db.pool())
        .await
        .unwrap();
    assert_eq!(left, 0, "the reserved catalog was left behind");
    let _ = shared;
}
both!(the_reserved_catalog_goes_with_its_workspace);

async fn paths_are_honest_and_a_big_file_streams(s: Server) {
    let ws = workspace_with_people(&s).await;
    for bad in [
        "shared/%2e%2e/x.txt",
        "shared/a/%2E%2E/b",
        "shared/a/../b.txt",
        "shared/./x",
        "shared/a%5Cb",
        "shared/a%00b",
    ] {
        let r = dav(&s, &bob(), "PUT", &ws, bad, b"x", &[]).await;
        assert!(
            r.status == 400 || r.status == 404,
            "{bad}: {} {}",
            r.status,
            r.text()
        );
        assert!(
            dav(&s, &bob(), "GET", &ws, bad, b"", &[]).await.status >= 400,
            "{bad} was read"
        );
    }
    assert_eq!(
        dav(
            &s,
            &bob(),
            "PROPFIND",
            &ws,
            "shared/",
            b"",
            &[("depth", "1")]
        )
        .await
        .status,
        207
    );
    assert!(
        !dav(
            &s,
            &bob(),
            "PROPFIND",
            &ws,
            "shared/",
            b"",
            &[("depth", "1")]
        )
        .await
        .text()
        .contains("x.txt")
    );
    // A file bigger than the server keeps in memory goes through whole (the test server allows 1 MiB for a body, so write 1 MiB less a bit).
    let big = vec![b'z'; 1_000_000];
    assert_eq!(
        dav(&s, &bob(), "PUT", &ws, "shared/big.bin", &big, &[])
            .await
            .status,
        201
    );
    let back = dav(&s, &bob(), "GET", &ws, "shared/big.bin", b"", &[]).await;
    assert_eq!(back.bytes.len(), big.len());
    let props = dav(
        &s,
        &bob(),
        "PROPFIND",
        &ws,
        "shared/big.bin",
        b"",
        &[("depth", "0")],
    )
    .await;
    assert!(
        props
            .text()
            .contains("<D:getcontentlength>1000000</D:getcontentlength>"),
        "{}",
        props.text()
    );
}
both!(paths_are_honest_and_a_big_file_streams);

async fn a_file_over_the_limit_is_refused_and_not_kept(small: Server) {
    let ws = workspace_with_people(&small).await;
    let big = vec![b'q'; 2048];
    let refused = dav(&small, &bob(), "PUT", &ws, "shared/too_big.bin", &big, &[]).await;
    assert_eq!(refused.status, 413, "{}", refused.text());
    assert_eq!(
        dav(&small, &bob(), "GET", &ws, "shared/too_big.bin", b"", &[])
            .await
            .status,
        404
    );
    assert_eq!(
        dav(
            &small,
            &bob(),
            "PUT",
            &ws,
            "shared/ok.bin",
            &[b'k'; 512],
            &[]
        )
        .await
        .status,
        201
    );
}

#[tokio::test]
async fn limit_sqlite() {
    a_file_over_the_limit_is_refused_and_not_kept(server_with(fresh_db(false).await, 1024).await)
        .await;
}

#[tokio::test]
#[ignore = "needs LOAMZ_TEST_POSTGRES_URL"]
async fn limit_postgres() {
    a_file_over_the_limit_is_refused_and_not_kept(server_with(fresh_db(true).await, 1024).await)
        .await;
}
