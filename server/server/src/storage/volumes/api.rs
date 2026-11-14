use axum::{
    Json,
    body::Body,
    extract::State,
    http::{HeaderValue, StatusCode, header},
    response::Response,
};
use serde_json::{Value, json};

use super::{
    dav,
    service::{self, Ask},
    workspace_files,
};
use crate::{
    governance::context::{FileCtx, WsCtx},
    kernel::{
        error::{Error, Result},
        http::Routes,
        state::Shared,
    },
};

fn ask(c: &FileCtx) -> Ask<'_> {
    Ask {
        identity: &c.0.identity,
        workspace: &c.0.workspace.id,
        org: c.0.org(),
        sides: &c.0.sides,
    }
}

fn param(c: &FileCtx, name: &str) -> Result<String> {
    c.0.params
        .get(name)
        .cloned()
        .ok_or_else(|| Error::Internal(format!("the route has no {name}")))
}

fn ws_ask(c: &WsCtx) -> Ask<'_> {
    Ask {
        identity: &c.identity,
        workspace: &c.workspace.id,
        org: c.org(),
        sides: &c.sides,
    }
}

/// One `WebDAV` call, whatever its method. Only a person's own token is accepted here: a running job's (`jt_…`) is not.
async fn webdav(
    State(app): State<Shared>,
    c: WsCtx,
    req: axum::extract::Request,
) -> Result<Response> {
    let (parts, body) = req.into_parts();
    let path = c.params.get("path").cloned().unwrap_or_default();
    let base = format!("/api/v1/workspaces/{}/dav", c.workspace.id);
    let call = dav::Call {
        method: &parts.method,
        path: &path,
        headers: &parts.headers,
        base: &base,
    };
    dav::handle(&app, &ws_ask(&c), call, body).await
}

/// The calls on the files of a volume: list, write, read and delete, and `WebDAV` over all of them.
#[must_use]
pub fn routes() -> Routes {
    let base = "/api/v1/workspaces/{ws}/volumes/{id}/files".to_owned();
    let one = format!("{base}/{{*path}}");
    let dav_base = "/api/v1/workspaces/{ws}/dav";
    Routes::new()
        .any_of(dav_base, &["GET"], webdav)
        .any_of(&format!("{dav_base}/"), &["GET"], webdav)
        .any_of(
            &format!("{dav_base}/{{*path}}"),
            &["GET", "PUT", "DELETE"],
            webdav,
        )
        .put(
            "/api/v1/workspaces/{ws}/workspace-files",
            |State(app): State<Shared>, c: WsCtx| async move {
                let p = workspace_files::ensure(&app, &ws_ask(&c)).await?;
                let item = |s: &crate::governance::catalogs::model::Securable| {
                    json!({
                        "id": s.id,
                        "name": s.name,
                        "path": format!("{}.{}.{}", p.catalog.name, p.schema.name, s.name),
                    })
                };
                Ok::<_, Error>(Json(json!({
                    "catalog": p.catalog.name,
                    "schema": p.schema.name,
                    "shared": item(&p.shared),
                    "home": item(&p.home),
                })))
            },
        )
        .get(&base, |State(app): State<Shared>, c: FileCtx| async move {
            let items: Vec<Value> = service::list(&app, &ask(&c), &param(&c, "id")?)
                .await?
                .into_iter()
                .map(|e| json!({"path": e.path, "size": e.size}))
                .collect();
            Ok::<_, Error>(Json(json!({"items": items})))
        })
        .put(
            &one,
            |State(app): State<Shared>, c: FileCtx, body: Body| async move {
                let (id, path) = (param(&c, "id")?, param(&c, "path")?);
                let size = service::put(&app, &ask(&c), &id, &path, body).await?;
                Ok::<_, Error>((
                    StatusCode::CREATED,
                    Json(json!({"path": path, "size": size})),
                ))
            },
        )
        // Always sent as a download that the browser may not guess the type of: a file here is data, never a page.
        .get(&one, |State(app): State<Shared>, c: FileCtx| async move {
            let (id, path) = (param(&c, "id")?, param(&c, "path")?);
            let (body, size) = service::get(&app, &ask(&c), &id, &path).await?;
            let mut res = Response::new(body);
            let h = res.headers_mut();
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
            Ok::<_, Error>(res)
        })
        .delete(&one, |State(app): State<Shared>, c: FileCtx| async move {
            let (id, path) = (param(&c, "id")?, param(&c, "path")?);
            service::delete(&app, &ask(&c), &id, &path).await?;
            Ok::<_, Error>(StatusCode::NO_CONTENT)
        })
}
