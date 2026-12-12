use axum::{
    Json,
    body::Body,
    extract::State,
    http::{HeaderValue, StatusCode, header},
    response::Response,
};
use serde::Serialize;
use utoipa::{OpenApi, ToSchema};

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
        openapi::Problem,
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

#[derive(Serialize, ToSchema)]
struct VolumeFile {
    path: String,
    size: u64,
}

#[derive(Serialize, ToSchema)]
struct VolumeFiles {
    items: Vec<VolumeFile>,
}

#[derive(Serialize, ToSchema)]
struct WorkspaceVolume {
    id: String,
    name: String,
    path: String,
}

#[derive(Serialize, ToSchema)]
struct WorkspaceFiles {
    catalog: String,
    schema: String,
    shared: WorkspaceVolume,
    home: WorkspaceVolume,
}

#[utoipa::path(
    put, path = "/api/v1/workspaces/{ws}/workspace-files", operation_id = "volumes_workspace_files", tag = "volumes", params(("ws" = String, Path, description = "A workspace id.")),
    summary = "Make the caller's places for code in this workspace (idempotent) and say where they are.",
    description = "Makes what is missing of the reserved catalog `workspace` (schema `files`, the volume `shared` that every member reads and writes, and the caller's own `home_<id>`) and gives the caller what they need to reach them. People cannot create, hand over or drop what is in it.",
    responses((status = 200, description = "The catalog, schema and the two volumes, each with its id and full name", body = WorkspaceFiles), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"))
)]
async fn workspace_files(State(app): State<Shared>, c: WsCtx) -> Result<Json<WorkspaceFiles>> {
    let p = workspace_files::ensure(&app, &ws_ask(&c)).await?;
    let item = |s: &crate::governance::catalogs::model::Securable| WorkspaceVolume {
        id: s.id.clone(),
        name: s.name.clone(),
        path: format!("{}.{}.{}", p.catalog.name, p.schema.name, s.name),
    };
    Ok(Json(WorkspaceFiles {
        shared: item(&p.shared),
        home: item(&p.home),
        catalog: p.catalog.name,
        schema: p.schema.name,
    }))
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/volumes/{id}/files", operation_id = "volumes_list", tag = "volumes", params(("ws" = String, Path, description = "A workspace id."), ("id" = String, Path, description = "A securable id, or `metastore` where grants are concerned.")),
    summary = "List the files of a volume. Needs READ VOLUME.",
    responses((status = 200, description = "OK", body = VolumeFiles), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"))
)]
async fn list(State(app): State<Shared>, c: FileCtx) -> Result<Json<VolumeFiles>> {
    let items = service::list(&app, &ask(&c), &param(&c, "id")?)
        .await?
        .into_iter()
        .map(|entry| VolumeFile {
            path: entry.path,
            size: entry.size,
        })
        .collect();
    Ok(Json(VolumeFiles { items }))
}

#[utoipa::path(
    put, path = "/api/v1/workspaces/{ws}/volumes/{id}/files/{path}", operation_id = "volumes_put", tag = "volumes", request_body(content = Vec<u8>, content_type = "application/octet-stream"), params(("ws" = String, Path, description = "A workspace id."), ("id" = String, Path, description = "A securable id, or `metastore` where grants are concerned."), ("path" = String, Path)),
    summary = "Upload a file (the request body is its bytes). Needs WRITE VOLUME.",
    responses((status = 201, description = "Stored", body = VolumeFile), (status = 400, description = "The request is not valid.", body = Problem, content_type = "application/problem+json"), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 403, description = "The caller lacks permission.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"), (status = 413, description = "The request did not complete.", body = Problem, content_type = "application/problem+json"))
)]
async fn put(
    State(app): State<Shared>,
    c: FileCtx,
    body: Body,
) -> Result<(StatusCode, Json<VolumeFile>)> {
    let (id, path) = (param(&c, "id")?, param(&c, "path")?);
    let size = service::put(&app, &ask(&c), &id, &path, body).await?;
    Ok((StatusCode::CREATED, Json(VolumeFile { path, size })))
}

/// Always sent as a download that the browser may not guess the type of.
async fn get(State(app): State<Shared>, c: FileCtx) -> Result<Response> {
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
    Ok(res)
}

#[utoipa::path(
    delete, path = "/api/v1/workspaces/{ws}/volumes/{id}/files/{path}", operation_id = "volumes_delete", tag = "volumes", params(("ws" = String, Path, description = "A workspace id."), ("id" = String, Path, description = "A securable id, or `metastore` where grants are concerned."), ("path" = String, Path)),
    summary = "Delete one file. Needs WRITE VOLUME.",
    responses((status = 204, description = "Deleted"), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 403, description = "The caller lacks permission.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"))
)]
async fn delete(State(app): State<Shared>, c: FileCtx) -> Result<StatusCode> {
    let (id, path) = (param(&c, "id")?, param(&c, "path")?);
    service::delete(&app, &ask(&c), &id, &path).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// The calls on the files of a volume, including the `WebDAV` bridge.
#[must_use]
pub fn routes() -> Routes {
    let base = "/api/v1/workspaces/{ws}/volumes/{id}/files";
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
        .put("/api/v1/workspaces/{ws}/workspace-files", workspace_files)
        .get(base, list)
        .put(&one, put)
        .get(&one, get)
        .delete(&one, delete)
}

/// This area's part of the `OpenAPI` document.
#[derive(OpenApi)]
#[openapi(
    paths(workspace_files, list, put, delete),
    components(schemas(Problem))
)]
pub struct Doc;
