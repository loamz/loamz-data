use axum::{
    Json,
    extract::{Query, State},
};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, OpenApi, ToSchema};

use super::service;
use crate::{
    governance::{context::OrgCtx, orgs::service as orgs},
    kernel::{
        error::{Error, Result},
        http::Routes,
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

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
struct Params {
    limit: Option<i64>,
    /// Only the entries about this object (its id).
    object: Option<String>,
}

#[derive(Serialize, ToSchema)]
struct AuditEntry {
    seq: i64,
    at_ms: i64,
    actor: String,
    on_behalf_of: String,
    action: String,
    target: String,
    outcome: String,
}

#[derive(Serialize, ToSchema)]
struct AuditEntries {
    items: Vec<AuditEntry>,
}

#[derive(Serialize, ToSchema)]
struct AuditVerdict {
    intact: bool,
    entries: i64,
    first_broken: Option<i64>,
}

#[utoipa::path(
    get, path = "/api/v1/orgs/{org}/audit", operation_id = "audit_list", tag = "audit", params(OrgPath, Params),
    summary = "The organization's recent audit entries, newest first. Account admins.",
    responses((status = 200, description = "OK", body = AuditEntries), Signed, Changes)
)]
/// The organization's recent entries. Reading the trail is for account admins.
async fn list(
    State(app): State<Shared>,
    c: OrgCtx,
    Query(p): Query<Params>,
) -> Result<Json<AuditEntries>> {
    orgs::require_admin(&app, &c.identity, &c.org).await?;
    let object = p.object.as_deref().filter(|o| !o.is_empty());
    if object.is_some_and(|o| !o.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')) {
        return Err(Error::Invalid("object is an id".into()));
    }
    let entries = service::recent(&app, &c.org, object, p.limit.unwrap_or(100)).await?;
    let items = entries
        .into_iter()
        .map(|e| AuditEntry {
            seq: e.seq,
            at_ms: e.at_ms,
            actor: e.actor,
            on_behalf_of: e.on_behalf_of,
            action: e.action,
            target: e.target,
            outcome: e.outcome,
        })
        .collect();
    Ok(Json(AuditEntries { items }))
}

#[utoipa::path(
    get, path = "/api/v1/orgs/{org}/audit/verify", operation_id = "audit_verify", tag = "audit", params(OrgPath),
    summary = "Walk the organization's whole hash chain. Account admins.",
    responses((status = 200, description = "`intact`, the entry count, and the first broken entry if any", body = AuditVerdict), Signed)
)]
async fn verify(State(app): State<Shared>, c: OrgCtx) -> Result<Json<AuditVerdict>> {
    orgs::require_admin_hidden(&app, &c.identity, &c.org).await?;
    let v = service::verify(&app, &c.org).await?;
    Ok(Json(AuditVerdict {
        intact: v.first_broken.is_none(),
        entries: v.entries,
        first_broken: v.first_broken,
    }))
}

#[must_use]
pub fn routes() -> Routes {
    Routes::new()
        .get("/api/v1/orgs/{org}/audit", list)
        .get("/api/v1/orgs/{org}/audit/verify", verify)
}

/// This area's part of the `OpenAPI` document.
#[derive(OpenApi)]
#[openapi(paths(list, verify), components(schemas(Problem)))]
pub struct Doc;
