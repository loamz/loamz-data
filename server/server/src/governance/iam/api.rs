use axum::{Json, body::Bytes, extract::State, http::StatusCode};
use serde::{Deserialize, Serialize};
use utoipa::{OpenApi, ToSchema};

use super::service;
use crate::{
    governance::{catalogs::service as catalogs, context::WsCtx},
    kernel::{
        authz::{Role, Target, metastore},
        error::{Error, Result},
        http::{Routes, json as body_json},
        openapi::Problem,
        state::Shared,
    },
};

/// `metastore` stands for the organization's metastore, where catalogs hang.
async fn resolve(app: &Shared, c: &WsCtx) -> Result<Target> {
    let id = c
        .params
        .get("id")
        .ok_or_else(|| Error::Internal("the route has no id".into()))?;
    if id == "metastore" {
        Ok(metastore(c.org()))
    } else {
        Ok(catalogs::target_in(app, &c.workspace.id, c.org(), id)
            .await?
            .1)
    }
}

#[derive(Deserialize, ToSchema)]
struct GrantRole {
    principal: String,
    role: String,
}

#[utoipa::path(
    put, path = "/api/v1/workspaces/{ws}/securables/{id}/grants", operation_id = "iam_assign", tag = "iam", params(("ws" = String, Path, description = "A workspace id."), ("id" = String, Path, description = "A securable id, or `metastore` where grants are concerned.")), request_body = GrantRole,
    summary = "Give a principal a role (reader, contributor, owner) here. The USE privileges are placed on the catalog and schema above. Needs MANAGE.",
    responses((status = 204, description = "Granted"), (status = 400, description = "The request is not valid.", body = Problem, content_type = "application/problem+json"), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 403, description = "The caller lacks permission.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"))
)]
async fn assign(State(app): State<Shared>, c: WsCtx, body: Bytes) -> Result<StatusCode> {
    let req: GrantRole = body_json(&body)?;
    let role = Role::parse(&req.role)
        .ok_or_else(|| Error::Invalid("role must be reader, contributor or owner".into()))?;
    let target = resolve(&app, &c).await?;
    service::assign(
        &app,
        &c.identity,
        c.org(),
        &c.sides,
        &target,
        &req.principal,
        role,
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    delete, path = "/api/v1/workspaces/{ws}/securables/{id}/grants/{principal}", operation_id = "iam_revoke", tag = "iam", params(("ws" = String, Path, description = "A workspace id."), ("id" = String, Path, description = "A securable id, or `metastore` where grants are concerned."), ("principal" = String, Path, description = "user:<id>, group:<path> or sp:<id>, percent-encoded.")),
    summary = "Take away everything a principal holds directly here. Needs MANAGE.",
    responses((status = 204, description = "Revoked"), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 403, description = "The caller lacks permission.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"))
)]
async fn revoke(State(app): State<Shared>, c: WsCtx) -> Result<StatusCode> {
    let principal = c.params.get("principal").cloned().unwrap_or_default();
    let target = resolve(&app, &c).await?;
    service::revoke(&app, &c.identity, c.org(), &c.sides, &target, &principal).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Serialize, ToSchema)]
struct Grant {
    principal: String,
    #[schema(required = true)]
    role: Option<&'static str>,
    privileges: Vec<String>,
}

#[derive(Serialize, ToSchema)]
struct Grants {
    items: Vec<Grant>,
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/securables/{id}/grants", operation_id = "iam_list", tag = "iam", params(("ws" = String, Path, description = "A workspace id."), ("id" = String, Path, description = "A securable id, or `metastore` where grants are concerned.")),
    summary = "Who holds what directly here. Needs MANAGE.",
    responses((status = 200, description = "OK", body = Grants), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 403, description = "The caller lacks permission.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"))
)]
async fn list(State(app): State<Shared>, c: WsCtx) -> Result<Json<Grants>> {
    let target = resolve(&app, &c).await?;
    let held = service::list(&app, &c.identity, c.org(), &c.sides, &target).await?;
    let items = held
        .into_iter()
        .map(|(principal, privileges)| Grant {
            principal,
            role: Role::of(&privileges).map(Role::as_str),
            privileges,
        })
        .collect();
    Ok(Json(Grants { items }))
}

#[must_use]
pub fn routes() -> Routes {
    Routes::new()
        .put("/api/v1/workspaces/{ws}/securables/{id}/grants", assign)
        .get("/api/v1/workspaces/{ws}/securables/{id}/grants", list)
        .delete(
            "/api/v1/workspaces/{ws}/securables/{id}/grants/{principal}",
            revoke,
        )
}

/// This area's part of the `OpenAPI` document.
#[derive(OpenApi)]
#[openapi(paths(assign, list, revoke), components(schemas(Problem)))]
pub struct Doc;
