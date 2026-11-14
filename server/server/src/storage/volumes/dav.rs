//! `WebDAV` over the files of volumes (proposal 0010): how an editor, `rclone` or a file manager reaches code kept in volumes.
//!
//! Hand-written, and small on purpose: the `dav-server` crate (Apache-2.0) expects a file system with seekable files, real directories and
//! modification times, and a volume is a flat set of paths in a bucket or a folder. Here a folder exists while a file is under it, so
//! `MKCOL` is accepted but keeps nothing until a file is put inside. Locking is not offered (DAV class 1).
//!
//! Every call goes through the file service with the caller's own rights, so a file read, written or deleted here is authorized, limited
//! and audited exactly as it is through the file API; what a person may not see is not found.

use std::fmt::Write as _;

use axum::{
    body::Body,
    http::{HeaderMap, HeaderValue, Method, StatusCode, header},
    response::Response,
};
use loamz_lake::files::Entry;
use std::collections::BTreeMap;

use super::{
    model::{self, DavPath},
    service::{self, Ask},
    workspace_files,
};
use crate::{
    governance::catalogs::service as catalogs,
    kernel::error::{Error, Result},
    kernel::state::App,
};

/// What a DAV call is about.
pub struct Call<'a> {
    pub method: &'a Method,
    /// The part of the address after `/dav/`, already decoded.
    pub path: &'a str,
    pub headers: &'a HeaderMap,
    /// The address up to and including `/dav`, for the links in an answer.
    pub base: &'a str,
}

const ALLOW: &str = "OPTIONS, GET, HEAD, PUT, DELETE, PROPFIND, MKCOL, MOVE, COPY";

fn plain(status: StatusCode) -> Response {
    let mut r = Response::new(Body::empty());
    *r.status_mut() = status;
    r
}

fn header_str<'a>(h: &'a HeaderMap, name: &str) -> Option<&'a str> {
    h.get(name).and_then(|v| v.to_str().ok())
}

fn bad_path() -> Error {
    Error::Invalid("that path is not valid".into())
}

/// Percent-encodes one segment of an address.
fn enc(segment: &str) -> String {
    let mut out = String::new();
    for b in segment.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(char::from(b));
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}

fn decode(s: &str) -> Option<String> {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = s.get(i + 1..i + 3)?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn escape_xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn http_date(ms: i64) -> String {
    chrono::DateTime::from_timestamp_millis(ms)
        .unwrap_or_default()
        .format("%a, %d %b %Y %H:%M:%S GMT")
        .to_string()
}

/// One thing in a `PROPFIND` answer.
struct Item {
    /// The address as the client should use it.
    href: String,
    name: String,
    dir: bool,
    size: u64,
    modified_ms: i64,
}

fn multistatus(items: &[Item]) -> Response {
    let mut xml =
        String::from("<?xml version=\"1.0\" encoding=\"utf-8\"?><D:multistatus xmlns:D=\"DAV:\">");
    for i in items {
        xml.push_str("<D:response><D:href>");
        xml.push_str(&escape_xml(&i.href));
        xml.push_str("</D:href><D:propstat><D:prop><D:displayname>");
        xml.push_str(&escape_xml(&i.name));
        xml.push_str("</D:displayname>");
        if i.dir {
            xml.push_str("<D:resourcetype><D:collection/></D:resourcetype>");
        } else {
            xml.push_str("<D:resourcetype/>");
            let _ = write!(xml, "<D:getcontentlength>{}</D:getcontentlength>", i.size);
            let _ = write!(
                xml,
                "<D:getetag>\"{:x}-{:x}\"</D:getetag>",
                i.size, i.modified_ms
            );
        }
        let _ = write!(
            xml,
            "<D:getlastmodified>{}</D:getlastmodified>",
            http_date(i.modified_ms)
        );
        xml.push_str("</D:prop><D:status>HTTP/1.1 200 OK</D:status></D:propstat></D:response>");
    }
    xml.push_str("</D:multistatus>");
    let mut r = Response::new(Body::from(xml));
    *r.status_mut() = StatusCode::MULTI_STATUS;
    r.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/xml; charset=utf-8"),
    );
    r
}

enum Node<'a> {
    File(&'a Entry),
    Dir,
}

fn node<'a>(entries: &'a [Entry], inside: &str) -> Option<Node<'a>> {
    if inside.is_empty() {
        return Some(Node::Dir);
    }
    if let Some(e) = entries.iter().find(|e| e.path == inside) {
        return Some(Node::File(e));
    }
    let prefix = format!("{inside}/");
    entries
        .iter()
        .any(|e| e.path.starts_with(&prefix))
        .then_some(Node::Dir)
}

struct Child {
    dir: bool,
    size: u64,
    modified_ms: i64,
}

fn children(entries: &[Entry], inside: &str) -> BTreeMap<String, Child> {
    let prefix = if inside.is_empty() {
        String::new()
    } else {
        format!("{inside}/")
    };
    let mut out: BTreeMap<String, Child> = BTreeMap::new();
    for e in entries {
        let Some(rest) = e.path.strip_prefix(&prefix) else {
            continue;
        };
        match rest.split_once('/') {
            Some((first, _)) => {
                let c = out.entry(first.to_owned()).or_insert(Child {
                    dir: true,
                    size: 0,
                    modified_ms: 0,
                });
                c.modified_ms = c.modified_ms.max(e.modified_ms);
            }
            None => {
                out.insert(
                    rest.to_owned(),
                    Child {
                        dir: false,
                        size: e.size,
                        modified_ms: e.modified_ms,
                    },
                );
            }
        }
    }
    out
}

fn newest(entries: &[Entry], inside: &str) -> i64 {
    let prefix = if inside.is_empty() {
        String::new()
    } else {
        format!("{inside}/")
    };
    entries
        .iter()
        .filter(|e| e.path.starts_with(&prefix))
        .map(|e| e.modified_ms)
        .max()
        .unwrap_or(0)
}

struct Located {
    id: String,
    /// The first segment as the client wrote it (`shared`, `home`, `catalog.schema.volume`).
    name: String,
    inside: String,
}

async fn locate(app: &App, ask: &Ask<'_>, raw: &str) -> Result<(Option<Located>, DavPath)> {
    let read = model::read_path(raw).ok_or_else(bad_path)?;
    let Some(which) = &read.volume else {
        return Ok((None, read));
    };
    let entry = workspace_files::volume_of(app, ask, which).await?;
    let name = raw
        .trim_matches('/')
        .split('/')
        .next()
        .unwrap_or_default()
        .to_owned();
    let located = Located {
        id: entry.id,
        name,
        inside: read.inside.clone(),
    };
    Ok((Some(located), read))
}

fn href(base: &str, name: &str, inside: &str, dir: bool) -> String {
    let mut out = format!("{base}/{}", enc(name));
    for part in inside.split('/').filter(|p| !p.is_empty()) {
        out.push('/');
        out.push_str(&enc(part));
    }
    if dir {
        out.push('/');
    }
    out
}

async fn propfind(app: &App, ask: &Ask<'_>, call: &Call<'_>) -> Result<Response> {
    // Depth 0 and 1 are served; "infinity", or none given, is read as 1.
    let deep = !matches!(header_str(call.headers, "depth"), Some("0"));
    let (loc, _) = locate(app, ask, call.path).await?;
    let Some(loc) = loc else {
        let mut items = vec![Item {
            href: format!("{}/", call.base),
            name: String::new(),
            dir: true,
            size: 0,
            modified_ms: 0,
        }];
        if deep {
            let mut names = vec!["shared".to_owned(), "home".to_owned()];
            let found = catalogs::search(
                app,
                ask.workspace,
                ask.org,
                ask.sides,
                catalogs::SearchRequest {
                    q: None,
                    kind: Some("volume".into()),
                    tag: None,
                    owner: None,
                    limit: Some(100),
                },
            )
            .await?;
            names.extend(
                found
                    .into_iter()
                    .map(|(_, path)| path)
                    .filter(|p| !p.starts_with(&format!("{}.", catalogs::RESERVED))),
            );
            for name in names {
                items.push(Item {
                    href: href(call.base, &name, "", true),
                    name,
                    dir: true,
                    size: 0,
                    modified_ms: 0,
                });
            }
        }
        return Ok(multistatus(&items));
    };
    let entries = service::list(app, ask, &loc.id).await?;
    let Some(here) = node(&entries, &loc.inside) else {
        return Err(Error::NotFound("not found".into()));
    };
    let last = loc.inside.rsplit('/').next().unwrap_or_default();
    let own_name = if loc.inside.is_empty() {
        loc.name.clone()
    } else {
        last.to_owned()
    };
    let mut items = Vec::new();
    match here {
        Node::File(e) => items.push(Item {
            href: href(call.base, &loc.name, &loc.inside, false),
            name: own_name,
            dir: false,
            size: e.size,
            modified_ms: e.modified_ms,
        }),
        Node::Dir => {
            items.push(Item {
                href: href(call.base, &loc.name, &loc.inside, true),
                name: own_name,
                dir: true,
                size: 0,
                modified_ms: newest(&entries, &loc.inside),
            });
            if deep {
                for (name, c) in children(&entries, &loc.inside) {
                    let inside = if loc.inside.is_empty() {
                        name.clone()
                    } else {
                        format!("{}/{name}", loc.inside)
                    };
                    items.push(Item {
                        href: href(call.base, &loc.name, &inside, c.dir),
                        name,
                        dir: c.dir,
                        size: c.size,
                        modified_ms: c.modified_ms,
                    });
                }
            }
        }
    }
    Ok(multistatus(&items))
}

async fn read(app: &App, ask: &Ask<'_>, call: &Call<'_>, head: bool) -> Result<Response> {
    let (loc, _) = locate(app, ask, call.path).await?;
    let Some(loc) = loc.filter(|l| !l.inside.is_empty()) else {
        let mut r = plain(StatusCode::METHOD_NOT_ALLOWED);
        r.headers_mut()
            .insert(header::ALLOW, HeaderValue::from_static(ALLOW));
        return Ok(r);
    };
    let (body, size) = service::get(app, ask, &loc.id, &loc.inside).await?;
    let mut res = Response::new(if head { Body::empty() } else { body });
    let h = res.headers_mut();
    // A file here is data, never a page.
    h.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/octet-stream"),
    );
    h.insert(
        header::CONTENT_DISPOSITION,
        HeaderValue::from_static("attachment"),
    );
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    h.insert(header::CONTENT_LENGTH, HeaderValue::from(size));
    Ok(res)
}

async fn put(app: &App, ask: &Ask<'_>, call: &Call<'_>, body: Body) -> Result<Response> {
    let (loc, _) = locate(app, ask, call.path).await?;
    let Some(loc) = loc.filter(|l| !l.inside.is_empty()) else {
        return Ok(plain(StatusCode::METHOD_NOT_ALLOWED));
    };
    service::put(app, ask, &loc.id, &loc.inside, body).await?;
    Ok(plain(StatusCode::CREATED))
}

/// The files at or under a path.
fn under(entries: &[Entry], inside: &str) -> Vec<String> {
    let prefix = format!("{inside}/");
    entries
        .iter()
        .filter(|e| e.path == inside || e.path.starts_with(&prefix))
        .map(|e| e.path.clone())
        .collect()
}

async fn delete(app: &App, ask: &Ask<'_>, call: &Call<'_>) -> Result<Response> {
    let (loc, _) = locate(app, ask, call.path).await?;
    let Some(loc) = loc.filter(|l| !l.inside.is_empty()) else {
        // A volume is dropped through the catalog, never from here.
        return Ok(plain(StatusCode::FORBIDDEN));
    };
    let entries = service::list(app, ask, &loc.id).await?;
    let files = under(&entries, &loc.inside);
    if files.is_empty() {
        return Err(Error::NotFound("not found".into()));
    }
    for path in files {
        service::delete(app, ask, &loc.id, &path).await?;
    }
    Ok(plain(StatusCode::NO_CONTENT))
}

async fn mkcol(app: &App, ask: &Ask<'_>, call: &Call<'_>) -> Result<Response> {
    let (loc, _) = locate(app, ask, call.path).await?;
    let Some(loc) = loc.filter(|l| !l.inside.is_empty()) else {
        return Ok(plain(StatusCode::METHOD_NOT_ALLOWED));
    };
    // A folder exists while a file is under it: say yes when the caller could put one there.
    service::require_write(app, ask, &loc.id).await?;
    Ok(plain(StatusCode::CREATED))
}

/// The address a `Destination` header names, read back to the path after `/dav/`.
fn destination(call: &Call<'_>) -> Result<String> {
    let given = header_str(call.headers, "destination").ok_or_else(bad_path)?;
    let url = reqwest::Url::parse("http://dav.invalid")
        .and_then(|base| base.join(given))
        .map_err(|_| bad_path())?;
    let rest = url
        .path()
        .strip_prefix(call.base)
        .and_then(|r| r.strip_prefix('/'))
        .ok_or_else(|| Error::Invalid("the destination is not in this workspace's files".into()))?;
    decode(rest).ok_or_else(bad_path)
}

async fn transfer(app: &App, ask: &Ask<'_>, call: &Call<'_>, mv: bool) -> Result<Response> {
    let (from, _) = locate(app, ask, call.path).await?;
    let to_raw = destination(call)?;
    let (to, _) = locate(app, ask, &to_raw).await?;
    let (Some(from), Some(to)) = (
        from.filter(|l| !l.inside.is_empty()),
        to.filter(|l| !l.inside.is_empty()),
    ) else {
        return Ok(plain(StatusCode::FORBIDDEN));
    };
    if from.id == to.id
        && (from.inside == to.inside || to.inside.starts_with(&format!("{}/", from.inside)))
    {
        return Ok(plain(StatusCode::FORBIDDEN));
    }
    let source = service::list(app, ask, &from.id).await?;
    let files = under(&source, &from.inside);
    if files.is_empty() {
        return Err(Error::NotFound("not found".into()));
    }
    let target = if from.id == to.id {
        source
    } else {
        service::list(app, ask, &to.id).await?
    };
    let existing = under(&target, &to.inside);
    let existed = !existing.is_empty();
    if existed && header_str(call.headers, "overwrite").is_some_and(|v| v.eq_ignore_ascii_case("F"))
    {
        return Ok(plain(StatusCode::PRECONDITION_FAILED));
    }
    // A copy over something that is there replaces it.
    if existed {
        for path in existing {
            service::delete(app, ask, &to.id, &path).await?;
        }
    }
    for path in &files {
        let tail = path
            .strip_prefix(&from.inside)
            .unwrap_or_default()
            .trim_start_matches('/');
        let dest = if tail.is_empty() {
            to.inside.clone()
        } else {
            format!("{}/{tail}", to.inside)
        };
        let (body, _) = service::get(app, ask, &from.id, path).await?;
        service::put(app, ask, &to.id, &dest, body).await?;
    }
    if mv {
        for path in &files {
            service::delete(app, ask, &from.id, path).await?;
        }
    }
    Ok(plain(if existed {
        StatusCode::NO_CONTENT
    } else {
        StatusCode::CREATED
    }))
}

/// Answers one `WebDAV` call.
///
/// # Errors
/// Not allowed, not found, not valid, or too large; the file service says which.
pub async fn handle(app: &App, ask: &Ask<'_>, call: Call<'_>, body: Body) -> Result<Response> {
    match call.method.as_str() {
        "OPTIONS" => {
            let mut r = plain(StatusCode::OK);
            let h = r.headers_mut();
            h.insert("dav", HeaderValue::from_static("1"));
            h.insert(header::ALLOW, HeaderValue::from_static(ALLOW));
            h.insert("ms-author-via", HeaderValue::from_static("DAV"));
            Ok(r)
        }
        "PROPFIND" => propfind(app, ask, &call).await,
        "GET" => read(app, ask, &call, false).await,
        "HEAD" => read(app, ask, &call, true).await,
        "PUT" => put(app, ask, &call, body).await,
        "DELETE" => delete(app, ask, &call).await,
        "MKCOL" => mkcol(app, ask, &call).await,
        "MOVE" => transfer(app, ask, &call, true).await,
        "COPY" => transfer(app, ask, &call, false).await,
        _ => {
            let mut r = plain(StatusCode::METHOD_NOT_ALLOWED);
            r.headers_mut()
                .insert(header::ALLOW, HeaderValue::from_static(ALLOW));
            Ok(r)
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn e(path: &str, size: u64, modified_ms: i64) -> Entry {
        Entry {
            path: path.into(),
            size,
            modified_ms,
        }
    }

    #[test]
    fn a_folder_is_what_has_a_file_under_it() {
        let files = vec![
            e("common/clean.py", 10, 5),
            e("common/sub/x.py", 3, 9),
            e("a.txt", 1, 1),
        ];
        assert!(matches!(node(&files, ""), Some(Node::Dir)));
        assert!(matches!(node(&files, "common"), Some(Node::Dir)));
        assert!(matches!(node(&files, "a.txt"), Some(Node::File(_))));
        assert!(node(&files, "com").is_none());
        let kids = children(&files, "common");
        assert_eq!(kids.len(), 2);
        assert!(kids["sub"].dir && kids["sub"].modified_ms == 9);
        assert!(!kids["clean.py"].dir && kids["clean.py"].size == 10);
        assert_eq!(newest(&files, "common"), 9);
        assert_eq!(under(&files, "common").len(), 2);
    }

    #[test]
    fn addresses_are_encoded_and_decoded() {
        assert_eq!(enc("a b/é"), "a%20b%2F%C3%A9");
        assert_eq!(decode("a%20b%2F%C3%A9").unwrap(), "a b/é");
        assert!(decode("%zz").is_none());
        assert_eq!(
            href("/x/dav", "shared", "a b/c.py", false),
            "/x/dav/shared/a%20b/c.py"
        );
        assert_eq!(href("/x/dav", "home", "", true), "/x/dav/home/");
    }
}
