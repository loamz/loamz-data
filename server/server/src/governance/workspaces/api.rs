use axum::{Json, body::Bytes, extract::State, http::StatusCode};
use serde::{Deserialize, Serialize};
use utoipa::{OpenApi, ToSchema};

use super::{
    git_credentials,
    model::{Role, ServicePrincipal, Workspace as WorkspaceRow},
    principals,
    service::{self, Standing},
};
use crate::{
    governance::{
        catalogs::service as catalogs,
        context::{OrgCtx, WsCtx},
    },
    kernel::{
        error::{Error, Result},
        http::{Routes, json as body_json},
        openapi::Problem,
        state::Shared,
    },
};

#[derive(Serialize, ToSchema)]
struct Workspace {
    id: String,
    org_id: String,
    name: String,
    created_ms: i64,
    admin: bool,
    role: &'static str,
    account_admin: bool,
    /// Only in the answer for one workspace: whether the person is an admin of it, whoever calls on their behalf. For an agent acting for a
    /// person the standing above is what both may do together; this is the person's own, which the agent needs to know who may see an
    /// admin's pages (the audit trail, the budget).
    #[serde(skip_serializing_if = "Option::is_none")]
    person_admin: Option<bool>,
}

fn view(w: &WorkspaceRow, standing: Standing) -> Workspace {
    Workspace {
        id: w.id.clone(),
        org_id: w.org_id.clone(),
        name: w.name.clone(),
        created_ms: w.created_ms,
        admin: standing.is_admin(),
        role: standing.role().as_str(),
        account_admin: standing == Standing::Account,
        person_admin: None,
    }
}

#[derive(Serialize, ToSchema)]
struct WorkspaceList {
    items: Vec<Workspace>,
}

#[derive(Serialize, ToSchema)]
struct Member {
    principal: String,
    role: &'static str,
}

#[derive(Serialize, ToSchema)]
struct Members {
    items: Vec<Member>,
}

#[derive(Serialize, ToSchema)]
struct Person {
    principal: String,
    name: String,
    email: Option<String>,
}

#[derive(Serialize, ToSchema)]
struct People {
    items: Vec<Person>,
}

#[derive(Serialize, ToSchema)]
struct Entitlement {
    principal: String,
    entitlement: String,
}

#[derive(Serialize, ToSchema)]
struct WorkspaceEntitlements {
    items: Vec<Entitlement>,
    available: [&'static str; 3],
}

#[derive(Serialize, ToSchema)]
struct WorkspaceServicePrincipal {
    id: String,
    name: String,
    principal: String,
    created_by: String,
    created_ms: i64,
}

#[derive(Serialize, ToSchema)]
struct Principals {
    items: Vec<WorkspaceServicePrincipal>,
}

#[derive(Serialize, ToSchema)]
struct PrincipalCreated {
    #[serde(flatten)]
    principal: WorkspaceServicePrincipal,
    token: String,
}

#[derive(Serialize, ToSchema)]
struct PrincipalToken {
    token: String,
}

#[derive(Serialize, ToSchema)]
struct GitCredential {
    host: String,
    username: String,
    created_ms: i64,
}

#[derive(Serialize, ToSchema)]
struct GitCredentials {
    items: Vec<GitCredential>,
    hosts: Vec<String>,
}

#[derive(Serialize, ToSchema)]
struct GitSecret {
    username: String,
    token: String,
}

fn param(c: &WsCtx, name: &str) -> Result<String> {
    c.params
        .get(name)
        .cloned()
        .ok_or_else(|| Error::Internal(format!("the route has no {name}")))
}

#[derive(Deserialize, ToSchema)]
struct WorkspaceName {
    name: String,
}

#[derive(Deserialize, ToSchema)]
struct Assign {
    principal: String,
    role: String,
}

#[derive(Deserialize, ToSchema)]
struct Entitle {
    principal: String,
    entitlement: String,
}

#[utoipa::path(
    get, path = "/api/v1/orgs/{org}/workspaces", operation_id = "workspaces_list", tag = "workspaces", params(("org" = String, Path, description = "An organization id: the Keycloak organization id, or personal:<subject> for your own space.")),
    summary = "The workspaces of the organization the caller can open.",
    responses((status = 200, description = "OK", body = WorkspaceList), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 403, description = "The caller lacks permission.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"))
)]
async fn list(State(app): State<Shared>, c: OrgCtx) -> Result<Json<WorkspaceList>> {
    let items = service::mine(&app, &c.identity, &c.org)
        .await?
        .iter()
        .map(|(w, s)| view(w, *s))
        .collect();
    Ok(Json(WorkspaceList { items }))
}

#[utoipa::path(
    post, path = "/api/v1/orgs/{org}/workspaces", operation_id = "workspaces_create", tag = "workspaces", params(("org" = String, Path, description = "An organization id: the Keycloak organization id, or personal:<subject> for your own space.")), request_body = WorkspaceName,
    summary = "Create a workspace. Account admins only; the creator becomes its admin.",
    responses((status = 201, description = "Created", body = Workspace), (status = 400, description = "The request is not valid.", body = Problem, content_type = "application/problem+json"), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 403, description = "The caller lacks permission.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"), (status = 409, description = "The change conflicts with current state.", body = Problem, content_type = "application/problem+json"))
)]
async fn create(
    State(app): State<Shared>,
    c: OrgCtx,
    body: Bytes,
) -> Result<(StatusCode, Json<Workspace>)> {
    let req: WorkspaceName = body_json(&body)?;
    let w = service::create(&app, &c.identity, &c.org, &req.name).await?;
    Ok((StatusCode::CREATED, Json(view(&w, Standing::Account))))
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}", operation_id = "workspaces_get", tag = "workspaces", params(("ws" = String, Path, description = "A workspace id.")),
    summary = "One workspace, and the caller's standing in it.",
    responses((status = 200, description = "OK", body = Workspace), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"))
)]
async fn get(State(app): State<Shared>, c: WsCtx) -> Result<Json<Workspace>> {
    let mut shown = view(&c.workspace, c.standing);
    // The person's side comes first.
    shown.person_admin = service::admin_sides(&app, &c.workspace.id, &c.sides[..1])
        .await?
        .first()
        .copied();
    Ok(Json(shown))
}

#[utoipa::path(
    put, path = "/api/v1/workspaces/{ws}", operation_id = "workspaces_rename", tag = "workspaces", params(("ws" = String, Path, description = "A workspace id.")), request_body = WorkspaceName,
    summary = "Rename a workspace (account admins).",
    responses((status = 200, description = "OK", body = Workspace), (status = 400, description = "The request is not valid.", body = Problem, content_type = "application/problem+json"), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 403, description = "The caller lacks permission.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"), (status = 409, description = "The change conflicts with current state.", body = Problem, content_type = "application/problem+json"))
)]
async fn rename(State(app): State<Shared>, c: WsCtx, body: Bytes) -> Result<Json<Workspace>> {
    let req: WorkspaceName = body_json(&body)?;
    let w = service::rename(&app, &c.identity, &c.workspace.id, &req.name).await?;
    Ok(Json(view(&w, c.standing)))
}

#[utoipa::path(
    delete, path = "/api/v1/workspaces/{ws}", operation_id = "workspaces_delete", tag = "workspaces", params(("ws" = String, Path, description = "A workspace id.")),
    summary = "Delete a workspace and its assignments. Remove its catalogs, compute and storage settings first.",
    responses((status = 204, description = "Deleted"), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 403, description = "The caller lacks permission.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"), (status = 409, description = "The change conflicts with current state.", body = Problem, content_type = "application/problem+json"))
)]
async fn delete(State(app): State<Shared>, c: WsCtx) -> Result<StatusCode> {
    // The workspace owns its catalogs and its compute; one that still has any cannot go (they would have nowhere to be).
    let catalogs = catalogs::count_in_workspace(&app, c.org(), &c.workspace.id).await?
        + crate::compute::service::count_in_workspace(&app, &c.workspace.id).await?;
    service::delete(&app, &c.identity, &c.workspace.id, catalogs).await?;
    // Its reserved catalog (code and files) goes with it.
    crate::governance::lifecycle::service::drop_reserved(
        &app,
        &c.identity,
        &c.workspace.id,
        c.org(),
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/members", operation_id = "workspaces_members", tag = "workspaces", params(("ws" = String, Path, description = "A workspace id.")),
    summary = "Who is assigned to the workspace, and as what. Workspace admins.",
    responses((status = 200, description = "OK", body = Members), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 403, description = "The caller lacks permission.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"))
)]
async fn members(State(app): State<Shared>, c: WsCtx) -> Result<Json<Members>> {
    let items = service::members(&app, &c.identity, &c.workspace.id)
        .await?
        .into_iter()
        .map(|m| Member {
            principal: m.principal,
            role: m.role.as_str(),
        })
        .collect();
    Ok(Json(Members { items }))
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/people", operation_id = "workspaces_people", tag = "workspaces", params(("ws" = String, Path, description = "A workspace id."), ("ids" = String, Query)),
    summary = "How to show people and service principals of the workspace (a name, and an email for a person).",
    description = "`ids` is a comma-separated list of principals (`user:<id>`, `sp:<id>`), at most 100. Anyone in the workspace may ask; only the workspace's own members, its service principals and the caller are answered, so this does not search the organization. A principal that is not answered is left out, and the caller shows its id.",
    responses((status = 200, description = "OK", body = People), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"))
)]
async fn people(
    State(app): State<Shared>,
    c: WsCtx,
    axum::extract::Query(q): axum::extract::Query<std::collections::HashMap<String, String>>,
) -> Result<Json<People>> {
    let wanted: Vec<String> = q
        .get("ids")
        .map(|s| {
            s.split(',')
                .map(|i| i.trim().to_owned())
                .filter(|i| !i.is_empty())
                .collect()
        })
        .unwrap_or_default();
    let items = service::people(&app, &c.identity, &c.workspace.id, &wanted)
        .await?
        .into_iter()
        .map(|p| Person {
            principal: p.principal,
            name: p.name,
            email: p.email,
        })
        .collect();
    Ok(Json(People { items }))
}

#[utoipa::path(
    put, path = "/api/v1/workspaces/{ws}/members", operation_id = "workspaces_assign", tag = "workspaces", params(("ws" = String, Path, description = "A workspace id.")), request_body = Assign,
    summary = "Assign a person, group or service principal a role (`viewer`, `analyst`, `user` or `admin`), or change their role. A viewer sees dashboards only; an analyst adds the catalog and SQL; the other places are closed to them (404).",
    responses((status = 204, description = "Assigned"), (status = 400, description = "The request is not valid.", body = Problem, content_type = "application/problem+json"), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 403, description = "The caller lacks permission.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"))
)]
async fn assign(State(app): State<Shared>, c: WsCtx, body: Bytes) -> Result<StatusCode> {
    let req: Assign = body_json(&body)?;
    let role = Role::parse(&req.role)
        .ok_or_else(|| Error::Invalid("role must be admin, user, analyst or viewer".into()))?;
    service::assign(&app, &c.identity, &c.workspace.id, &req.principal, role).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    delete, path = "/api/v1/workspaces/{ws}/members/{principal}", operation_id = "workspaces_unassign", tag = "workspaces", params(("ws" = String, Path, description = "A workspace id."), ("principal" = String, Path, description = "user:<id>, group:<path> or sp:<id>, percent-encoded.")),
    summary = "Take a principal out of the workspace. A workspace keeps one admin.",
    responses((status = 204, description = "Removed"), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 403, description = "The caller lacks permission.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"), (status = 409, description = "The change conflicts with current state.", body = Problem, content_type = "application/problem+json"))
)]
async fn unassign(State(app): State<Shared>, c: WsCtx) -> Result<StatusCode> {
    service::unassign(&app, &c.identity, &c.workspace.id, &param(&c, "principal")?).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/entitlements", operation_id = "workspaces_entitlements", tag = "workspaces", params(("ws" = String, Path, description = "A workspace id.")),
    summary = "What assigned principals are entitled to.",
    responses((status = 200, description = "OK", body = WorkspaceEntitlements), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 403, description = "The caller lacks permission.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"))
)]
async fn entitlements(State(app): State<Shared>, c: WsCtx) -> Result<Json<WorkspaceEntitlements>> {
    let items = service::entitlements(&app, &c.identity, &c.workspace.id)
        .await?
        .into_iter()
        .map(|(p, e)| Entitlement {
            principal: p,
            entitlement: e,
        })
        .collect();
    Ok(Json(WorkspaceEntitlements {
        items,
        available: super::model::ENTITLEMENTS,
    }))
}

#[utoipa::path(
    put, path = "/api/v1/workspaces/{ws}/entitlements", operation_id = "workspaces_entitle", tag = "workspaces", params(("ws" = String, Path, description = "A workspace id.")), request_body = Entitle,
    summary = "Give an entitlement (`sql-access`, `compute-create`, `sandbox-access`) to an assigned principal.",
    responses((status = 204, description = "Given"), (status = 400, description = "The request is not valid.", body = Problem, content_type = "application/problem+json"), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 403, description = "The caller lacks permission.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"))
)]
async fn entitle(State(app): State<Shared>, c: WsCtx, body: Bytes) -> Result<StatusCode> {
    let req: Entitle = body_json(&body)?;
    service::set_entitlement(
        &app,
        &c.identity,
        &c.workspace.id,
        &req.principal,
        &req.entitlement,
        true,
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    delete, path = "/api/v1/workspaces/{ws}/entitlements/{principal}/{entitlement}", operation_id = "workspaces_unentitle", tag = "workspaces", params(("ws" = String, Path, description = "A workspace id."), ("principal" = String, Path, description = "user:<id>, group:<path> or sp:<id>, percent-encoded."), ("entitlement" = String, Path)),
    summary = "Take an entitlement away.",
    responses((status = 204, description = "Removed"), (status = 400, description = "The request is not valid.", body = Problem, content_type = "application/problem+json"), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 403, description = "The caller lacks permission.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"))
)]
async fn unentitle(State(app): State<Shared>, c: WsCtx) -> Result<StatusCode> {
    service::set_entitlement(
        &app,
        &c.identity,
        &c.workspace.id,
        &param(&c, "principal")?,
        &param(&c, "entitlement")?,
        false,
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

fn service_principal(sp: &ServicePrincipal) -> WorkspaceServicePrincipal {
    WorkspaceServicePrincipal {
        id: sp.id.clone(),
        name: sp.name.clone(),
        principal: sp.principal(),
        created_by: sp.created_by.clone(),
        created_ms: sp.created_ms,
    }
}

/// Makes a service principal. Its token is in the answer, once.
#[utoipa::path(
    post, path = "/api/v1/workspaces/{ws}/service-principals", operation_id = "workspaces_create_service_principal", tag = "workspaces", params(("ws" = String, Path, description = "A workspace id.")), request_body = WorkspaceName,
    summary = "Make a service principal (a BI tool, an ML app, a pipeline) of this workspace. Workspace admins.",
    description = "Its token is in the answer, once. It starts with `lsp_`, is sent as a bearer token like any other, and opens only this workspace. The principal is `sp:<id>`; give it grants and entitlements like anyone's.",
    responses((status = 201, description = "Created", body = PrincipalCreated), (status = 400, description = "The request is not valid.", body = Problem, content_type = "application/problem+json"), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 403, description = "The caller lacks permission.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"), (status = 409, description = "The change conflicts with current state.", body = Problem, content_type = "application/problem+json"))
)]
async fn create_service_principal(
    State(app): State<Shared>,
    c: WsCtx,
    body: Bytes,
) -> Result<(StatusCode, Json<PrincipalCreated>)> {
    let req: WorkspaceName = body_json(&body)?;
    let (sp, token) = principals::create(&app, &c.identity, &c.workspace.id, &req.name).await?;
    Ok((
        StatusCode::CREATED,
        Json(PrincipalCreated {
            principal: service_principal(&sp),
            token,
        }),
    ))
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/service-principals", operation_id = "workspaces_service_principals", tag = "workspaces", params(("ws" = String, Path, description = "A workspace id.")),
    summary = "The workspace's service principals (never their tokens). Workspace admins.",
    responses((status = 200, description = "OK", body = Principals), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 403, description = "The caller lacks permission.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"))
)]
async fn service_principals(State(app): State<Shared>, c: WsCtx) -> Result<Json<Principals>> {
    let items = principals::list(&app, &c.identity, &c.workspace.id)
        .await?
        .iter()
        .map(service_principal)
        .collect();
    Ok(Json(Principals { items }))
}

#[utoipa::path(
    post, path = "/api/v1/workspaces/{ws}/service-principals/{id}/token", operation_id = "workspaces_renew_service_principal_token", tag = "workspaces", params(("ws" = String, Path, description = "A workspace id."), ("id" = String, Path)),
    summary = "Give a service principal a new token (in the answer, once); the old one stops working at once.",
    responses((status = 200, description = "OK", body = PrincipalToken), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 403, description = "The caller lacks permission.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"))
)]
async fn renew_service_principal_token(
    State(app): State<Shared>,
    c: WsCtx,
) -> Result<Json<PrincipalToken>> {
    let token = principals::rotate(&app, &c.identity, &c.workspace.id, &param(&c, "id")?).await?;
    Ok(Json(PrincipalToken { token }))
}

#[utoipa::path(
    delete, path = "/api/v1/workspaces/{ws}/service-principals/{id}", operation_id = "workspaces_delete_service_principal", tag = "workspaces", params(("ws" = String, Path, description = "A workspace id."), ("id" = String, Path)),
    summary = "Remove a service principal; its token stops working at once.",
    responses((status = 204, description = "Removed"), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 403, description = "The caller lacks permission.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"))
)]
async fn delete_service_principal(State(app): State<Shared>, c: WsCtx) -> Result<StatusCode> {
    principals::delete(&app, &c.identity, &c.workspace.id, &param(&c, "id")?).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, ToSchema)]
struct GitSignIn {
    username: String,
    token: String,
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/git-credentials", operation_id = "workspaces_git_list", tag = "workspaces", params(("ws" = String, Path, description = "A workspace id.")),
    summary = "The caller's saved git sign-ins in the workspace (hosts and user names, never tokens), and the hosts that are allowed.",
    responses((status = 200, description = "OK", body = GitCredentials), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"))
)]
async fn git_list(State(app): State<Shared>, c: WsCtx) -> Result<Json<GitCredentials>> {
    let items = git_credentials::list(&app, &c.identity, &c.workspace.id)
        .await?
        .iter()
        .map(|g| GitCredential {
            host: g.host.clone(),
            username: g.username.clone(),
            created_ms: g.created_ms,
        })
        .collect();
    Ok(Json(GitCredentials {
        items,
        hosts: app.git_hosts.clone(),
    }))
}

#[utoipa::path(
    put, path = "/api/v1/workspaces/{ws}/git-credentials/{host}", operation_id = "workspaces_git_save", tag = "workspaces", params(("ws" = String, Path, description = "A workspace id."), ("host" = String, Path, description = "A git host the workspace allows, such as `github.com`.")), request_body = GitSignIn,
    summary = "Save or replace the caller's token for a git host (body `username`, `token`).",
    description = "Only a person's own session can do this, never their editor. The token goes to the vault; the database keeps only where it is.",
    responses((status = 204, description = "Saved"), (status = 400, description = "The request is not valid.", body = Problem, content_type = "application/problem+json"), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"))
)]
async fn git_save(State(app): State<Shared>, c: WsCtx, body: Bytes) -> Result<StatusCode> {
    let req: GitSignIn = body_json(&body)?;
    git_credentials::save(
        &app,
        &c.identity,
        &c.workspace.id,
        &param(&c, "host")?,
        &req.username,
        &req.token,
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    delete, path = "/api/v1/workspaces/{ws}/git-credentials/{host}", operation_id = "workspaces_git_remove", tag = "workspaces", params(("ws" = String, Path, description = "A workspace id."), ("host" = String, Path, description = "A git host the workspace allows, such as `github.com`.")),
    summary = "Remove the caller's token for a git host.",
    responses((status = 204, description = "Removed"), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"))
)]
async fn git_remove(State(app): State<Shared>, c: WsCtx) -> Result<StatusCode> {
    git_credentials::remove(&app, &c.identity, &c.workspace.id, &param(&c, "host")?).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/git-credentials/{host}/secret", operation_id = "workspaces_git_secret", tag = "workspaces", params(("ws" = String, Path, description = "A workspace id."), ("host" = String, Path, description = "A git host the workspace allows, such as `github.com`.")),
    summary = "The user name and token git needs for a host, for the caller's own editor (`git-credential-loamz`).",
    description = "Audited every time. Only the person's editor token (or the person) gets an answer; an agent or a job acting for them does not.",
    responses((status = 200, description = "The user name and the token", body = GitSecret), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"))
)]
async fn git_secret(State(app): State<Shared>, c: WsCtx) -> Result<Json<GitSecret>> {
    let (username, token) =
        git_credentials::reveal(&app, &c.identity, &c.workspace.id, &param(&c, "host")?).await?;
    Ok(Json(GitSecret { username, token }))
}

#[must_use]
pub fn routes() -> Routes {
    Routes::new()
        .get("/api/v1/orgs/{org}/workspaces", list)
        .post("/api/v1/orgs/{org}/workspaces", create)
        .get("/api/v1/workspaces/{ws}", get)
        .put("/api/v1/workspaces/{ws}", rename)
        .delete("/api/v1/workspaces/{ws}", delete)
        .get("/api/v1/workspaces/{ws}/members", members)
        .get("/api/v1/workspaces/{ws}/people", people)
        .put("/api/v1/workspaces/{ws}/members", assign)
        .delete("/api/v1/workspaces/{ws}/members/{principal}", unassign)
        .get("/api/v1/workspaces/{ws}/entitlements", entitlements)
        .put("/api/v1/workspaces/{ws}/entitlements", entitle)
        .delete(
            "/api/v1/workspaces/{ws}/entitlements/{principal}/{entitlement}",
            unentitle,
        )
        .get(
            "/api/v1/workspaces/{ws}/service-principals",
            service_principals,
        )
        .post(
            "/api/v1/workspaces/{ws}/service-principals",
            create_service_principal,
        )
        .post(
            "/api/v1/workspaces/{ws}/service-principals/{id}/token",
            renew_service_principal_token,
        )
        .delete(
            "/api/v1/workspaces/{ws}/service-principals/{id}",
            delete_service_principal,
        )
        .get("/api/v1/workspaces/{ws}/git-credentials", git_list)
        .put("/api/v1/workspaces/{ws}/git-credentials/{host}", git_save)
        .delete("/api/v1/workspaces/{ws}/git-credentials/{host}", git_remove)
        .get(
            "/api/v1/workspaces/{ws}/git-credentials/{host}/secret",
            git_secret,
        )
        .merge(super::ide::routes())
}

/// This area's part of the `OpenAPI` document.
#[derive(OpenApi)]
#[openapi(
    paths(
        list,
        create,
        get,
        rename,
        delete,
        members,
        people,
        assign,
        unassign,
        entitlements,
        entitle,
        unentitle,
        service_principals,
        create_service_principal,
        renew_service_principal_token,
        delete_service_principal,
        git_list,
        git_save,
        git_remove,
        git_secret
    ),
    components(schemas(Problem))
)]
pub struct Doc;
