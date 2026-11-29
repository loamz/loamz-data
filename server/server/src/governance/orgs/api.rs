use axum::{
    Json,
    body::Bytes,
    extract::{Path, State},
    http::StatusCode,
};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, OpenApi, ToSchema};

use super::{model::Entitlements, service};
use crate::{
    governance::{context::OrgCtx, workspaces::service as workspaces},
    kernel::{
        auth::Identity,
        error::Result,
        http::{Routes, json as body_json},
        openapi::{Changes, Problem, Signed},
        state::Shared,
    },
};

/// An organization id: the Keycloak organization id, or `personal:<subject>` for your own space.
#[derive(IntoParams)]
#[into_params(parameter_in = Path)]
#[allow(dead_code)]
struct OrgPath {
    org: String,
}

/// An organization the caller belongs to.
#[derive(Serialize, ToSchema)]
struct OrgMembership {
    id: String,
    alias: String,
    /// `org` (a Keycloak organization) or `personal` (one person's own space).
    kind: String,
    /// Whether Data has an account for it yet.
    has_account: bool,
    account_admin: bool,
}

/// A workspace the caller can open.
#[derive(Serialize, ToSchema)]
struct WorkspaceMembership {
    id: String,
    name: String,
    org_id: String,
    org_alias: String,
    admin: bool,
    /// `admin`, `member` or `viewer`.
    role: String,
}

/// Who the token says the caller is.
#[derive(Serialize, ToSchema)]
struct Me {
    subject: String,
    name: String,
    email: String,
    platform_admin: bool,
    /// `person` or `service`.
    kind: String,
    /// Group paths from Keycloak, such as `/finance/analysts`.
    groups: Vec<String>,
    /// The agent acting for the person, if one is.
    agent: Option<String>,
    orgs: Vec<OrgMembership>,
    workspaces: Vec<WorkspaceMembership>,
}

/// The Data account of an organization.
#[derive(Serialize, ToSchema)]
struct Account {
    id: String,
    alias: String,
}

/// Someone just added to an organization.
#[derive(Serialize, ToSchema)]
struct Invited {
    subject: String,
    email: String,
    /// Set only when the person was made now: shown once, and changed at the first sign-in.
    temporary_password: Option<String>,
}

/// A new organization and its first admin.
#[derive(Serialize, ToSchema)]
struct OrganizationCreated {
    id: String,
    alias: String,
    admin: Invited,
}

/// The principals who manage an account.
#[derive(Serialize, ToSchema)]
struct Admins {
    /// `user:`, `group:` or `sp:` names.
    items: Vec<String>,
}

/// Who the token says the caller is, the organizations they belong to, and the workspaces they can open.
#[utoipa::path(
    get, path = "/api/v1/me", operation_id = "me_get", tag = "organizations",
    summary = "Who the token says the caller is, their organizations (including their own space) and the workspaces they can open.",
    description = "A person's own space and a workspace in it are made on first use.",
    responses((status = 200, description = "The caller.", body = Me), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"))
)]
async fn me(State(app): State<Shared>, identity: Identity) -> Result<Json<Me>> {
    let memberships = service::memberships(&app, &identity).await?;
    let mut spaces = Vec::new();
    for m in &memberships {
        if !m.has_account {
            continue;
        }
        let mut mine = workspaces::mine(&app, &identity, &m.id).await?;
        // A person's own space, and an organization its admin has just set up, always have somewhere to work.
        // (Never from a person's code editor: it sees its one workspace and makes nothing.)
        if mine.is_empty() && !identity.is_editor() && (m.kind == "personal" || m.admin) {
            let name = if m.kind == "personal" {
                "Personal"
            } else {
                "Main"
            };
            workspaces::create(&app, &identity, &m.id, name).await?;
            mine = workspaces::mine(&app, &identity, &m.id).await?;
        }
        for (w, standing) in mine {
            spaces.push(WorkspaceMembership {
                id: w.id,
                name: w.name,
                org_id: m.id.clone(),
                org_alias: m.alias.clone(),
                admin: standing.is_admin(),
                role: standing.role().as_str().to_owned(),
            });
        }
    }
    let orgs = memberships
        .into_iter()
        .map(|m| OrgMembership {
            id: m.id,
            alias: m.alias,
            kind: m.kind,
            has_account: m.has_account,
            account_admin: m.admin,
        })
        .collect();
    Ok(Json(Me {
        subject: identity.subject.clone(),
        name: identity.name.clone(),
        email: identity.email.clone(),
        platform_admin: identity.has_role(crate::kernel::auth::PLATFORM_ADMIN_ROLE),
        kind: match identity.kind {
            crate::kernel::auth::Kind::Person => "person",
            crate::kernel::auth::Kind::Service => "service",
        }
        .to_owned(),
        groups: identity.groups.clone(),
        agent: identity.actor.clone(),
        orgs,
        workspaces: spaces,
    }))
}

/// Creates the Data account of an organization the caller belongs to (needs the Keycloak role `account-admin`).
#[utoipa::path(
    post, path = "/api/v1/orgs/{org}/account", operation_id = "orgs_create_account", tag = "organizations", params(OrgPath),
    summary = "Create the Data account of an organization the caller belongs to. Needs the Keycloak role `account-admin`; the creator becomes its first admin.",
    responses((status = 201, description = "Created.", body = Account), Signed, Changes, (status = 409, description = "It already has an account.", body = Problem, content_type = "application/problem+json"))
)]
async fn create_account(
    State(app): State<Shared>,
    identity: Identity,
    Path(org): Path<String>,
) -> Result<(StatusCode, Json<Account>)> {
    let o = service::create(&app, &identity, &org).await?;
    Ok((
        StatusCode::CREATED,
        Json(Account {
            id: o.id,
            alias: o.alias,
        }),
    ))
}

/// What the installation's admin gives to make an organization.
#[derive(Deserialize, ToSchema)]
struct NewOrganization {
    alias: String,
    admin_email: String,
    admin_name: String,
}

fn invited(i: &super::model::Invited) -> Invited {
    Invited {
        subject: i.subject.clone(),
        email: i.email.clone(),
        temporary_password: i.temporary_password.clone(),
    }
}

/// Makes an organization and its first admin (the installation's admin only). The temporary password is shown once.
#[utoipa::path(
    post, path = "/api/v1/orgs", operation_id = "orgs_create", tag = "organizations", request_body = NewOrganization,
    summary = "Make an organization and its first admin. Only the installation's admin (the Keycloak role `platform-admin`) can.",
    description = "The first admin is made in the directory if new, with a temporary password shown once in the answer; they must change it at their first sign-in. Asking again for an organization that exists is a conflict.",
    responses((status = 201, description = "Created.", body = OrganizationCreated), Signed, Changes, (status = 409, description = "The organization exists.", body = Problem, content_type = "application/problem+json"), (status = 503, description = "The directory of people is not connected.", body = Problem, content_type = "application/problem+json"))
)]
async fn create_org(
    State(app): State<Shared>,
    identity: Identity,
    body: Bytes,
) -> Result<(StatusCode, Json<OrganizationCreated>)> {
    let req: NewOrganization = body_json(&body)?;
    let (o, first) = service::create_org(
        &app,
        &identity,
        &req.alias,
        &req.admin_email,
        &req.admin_name,
    )
    .await?;
    Ok((
        StatusCode::CREATED,
        Json(OrganizationCreated {
            id: o.id,
            alias: o.alias,
            admin: invited(&first),
        }),
    ))
}

/// Who to add to an organization.
#[derive(Deserialize, ToSchema)]
struct NewPerson {
    email: String,
    name: String,
}

/// Adds a person to the organization; a new one gets a temporary password, shown once.
#[utoipa::path(
    post, path = "/api/v1/orgs/{org}/people", operation_id = "orgs_add_person", tag = "organizations", params(OrgPath), request_body = NewPerson,
    summary = "Add a person to the organization; a new one gets a temporary password, shown once.",
    responses((status = 201, description = "Added.", body = Invited), Signed, Changes)
)]
async fn add_person(
    State(app): State<Shared>,
    c: OrgCtx,
    body: Bytes,
) -> Result<(StatusCode, Json<Invited>)> {
    let req: NewPerson = body_json(&body)?;
    let added = service::add_person(&app, &c.identity, &c.org, &req.email, &req.name).await?;
    Ok((StatusCode::CREATED, Json(invited(&added))))
}

#[utoipa::path(
    get, path = "/api/v1/orgs/{org}/admins", operation_id = "orgs_list_admins", tag = "organizations", params(OrgPath),
    summary = "Who manages the account (account admins).",
    responses((status = 200, description = "The admins.", body = Admins), Signed, Changes)
)]
async fn admins(State(app): State<Shared>, c: OrgCtx) -> Result<Json<Admins>> {
    Ok(Json(Admins {
        items: service::admins(&app, &c.identity, &c.org).await?,
    }))
}

/// A user, group or service principal, named `user:`, `group:` or `sp:` and the name.
#[derive(Deserialize, ToSchema)]
struct Principal {
    principal: String,
}

#[utoipa::path(
    put, path = "/api/v1/orgs/{org}/admins", operation_id = "orgs_add_admin", tag = "organizations", params(OrgPath), request_body = Principal,
    summary = "Make a principal an account admin.",
    responses((status = 204, description = "Added."), Signed, Changes)
)]
async fn add_admin(State(app): State<Shared>, c: OrgCtx, body: Bytes) -> Result<StatusCode> {
    let req: Principal = body_json(&body)?;
    service::add_admin(&app, &c.identity, &c.org, &req.principal).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    delete, path = "/api/v1/orgs/{org}/admins/{principal}", operation_id = "orgs_remove_admin", tag = "organizations",
    params(OrgPath, ("principal" = String, Path, description = "The principal to remove, as `user:`, `group:` or `sp:` and the name.")),
    summary = "Take a principal off the account's admins.",
    responses((status = 204, description = "Removed."), Signed, Changes)
)]
async fn remove_admin(State(app): State<Shared>, c: OrgCtx) -> Result<StatusCode> {
    let principal = c.params.get("principal").cloned().unwrap_or_default();
    service::remove_admin(&app, &c.identity, &c.org, &principal).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Whether the organization is suspended.
#[derive(Deserialize, ToSchema)]
struct Suspension {
    suspended: bool,
}

#[utoipa::path(
    put, path = "/api/v1/platform/orgs/{org}/suspension", operation_id = "platform_set_suspension", tag = "organizations", params(OrgPath), request_body = Suspension,
    summary = "Suspend or resume an organization. Only the installation's admin.",
    responses((status = 204, description = "Done."), Signed, Changes)
)]
async fn set_suspension(
    State(app): State<Shared>,
    identity: Identity,
    Path(org): Path<String>,
    body: Bytes,
) -> Result<StatusCode> {
    service::require_platform_admin(&identity)?;
    let req: Suspension = body_json(&body)?;
    service::set_suspended(&app, &identity, &org, req.suspended).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    get, path = "/api/v1/orgs/{org}/entitlements", operation_id = "orgs_get_entitlements", tag = "organizations", params(OrgPath),
    summary = "The organization's limits.",
    responses((status = 200, description = "The limits; a missing one means the server's default.", body = Entitlements), Signed, Changes)
)]
async fn entitlements(State(app): State<Shared>, c: OrgCtx) -> Result<Json<Entitlements>> {
    Ok(Json(
        service::entitlements(&app, &c.identity, &c.org).await?,
    ))
}

#[utoipa::path(
    put, path = "/api/v1/orgs/{org}/entitlements", operation_id = "orgs_set_entitlements", tag = "organizations", params(OrgPath), request_body = Entitlements,
    summary = "Set the organization's limits.",
    responses((status = 204, description = "Set."), Signed, Changes)
)]
async fn set_entitlements(State(app): State<Shared>, c: OrgCtx, body: Bytes) -> Result<StatusCode> {
    let req: Entitlements = body_json(&body)?;
    service::set_entitlements(&app, &c.identity, &c.org, req).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[must_use]
pub fn routes() -> Routes {
    Routes::new()
        .get("/api/v1/me", me)
        .post("/api/v1/orgs", create_org)
        .post("/api/v1/orgs/{org}/account", create_account)
        .post("/api/v1/orgs/{org}/people", add_person)
        .get("/api/v1/orgs/{org}/admins", admins)
        .put("/api/v1/orgs/{org}/admins", add_admin)
        .delete("/api/v1/orgs/{org}/admins/{principal}", remove_admin)
        .put("/api/v1/orgs/{org}/entitlements", set_entitlements)
        .get("/api/v1/orgs/{org}/entitlements", entitlements)
        .put("/api/v1/platform/orgs/{org}/suspension", set_suspension)
}

/// This area's part of the `OpenAPI` document.
#[derive(OpenApi)]
#[openapi(
    paths(
        me,
        create_org,
        create_account,
        add_person,
        admins,
        add_admin,
        remove_admin,
        set_entitlements,
        entitlements,
        set_suspension
    ),
    components(schemas(Problem))
)]
pub struct Doc;
