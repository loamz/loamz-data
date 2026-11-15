use axum::{Json, body::Bytes, extract::State, http::StatusCode};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{
    git_credentials,
    model::{Role, ServicePrincipal, Workspace},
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
        state::Shared,
    },
};

fn view(w: &Workspace, standing: Standing) -> Value {
    json!({"id": w.id, "org_id": w.org_id, "name": w.name, "created_ms": w.created_ms, "admin": standing.is_admin(), "role": standing.role().as_str(), "account_admin": standing == Standing::Account})
}

fn param(c: &WsCtx, name: &str) -> Result<String> {
    c.params
        .get(name)
        .cloned()
        .ok_or_else(|| Error::Internal(format!("the route has no {name}")))
}

#[derive(Deserialize)]
struct Name {
    name: String,
}

#[derive(Deserialize)]
struct Assign {
    principal: String,
    role: String,
}

#[derive(Deserialize)]
struct Entitle {
    principal: String,
    entitlement: String,
}

async fn list(State(app): State<Shared>, c: OrgCtx) -> Result<Json<Value>> {
    let items: Vec<Value> = service::mine(&app, &c.identity, &c.org)
        .await?
        .iter()
        .map(|(w, s)| view(w, *s))
        .collect();
    Ok(Json(json!({"items": items})))
}

async fn create(
    State(app): State<Shared>,
    c: OrgCtx,
    body: Bytes,
) -> Result<(StatusCode, Json<Value>)> {
    let req: Name = body_json(&body)?;
    let w = service::create(&app, &c.identity, &c.org, &req.name).await?;
    Ok((StatusCode::CREATED, Json(view(&w, Standing::Account))))
}

async fn get(c: WsCtx) -> Json<Value> {
    Json(view(&c.workspace, c.standing))
}

async fn rename(State(app): State<Shared>, c: WsCtx, body: Bytes) -> Result<Json<Value>> {
    let req: Name = body_json(&body)?;
    let w = service::rename(&app, &c.identity, &c.workspace.id, &req.name).await?;
    Ok(Json(view(&w, c.standing)))
}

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

async fn members(State(app): State<Shared>, c: WsCtx) -> Result<Json<Value>> {
    let items: Vec<Value> = service::members(&app, &c.identity, &c.workspace.id)
        .await?
        .into_iter()
        .map(|m| json!({"principal": m.principal, "role": m.role.as_str()}))
        .collect();
    Ok(Json(json!({"items": items})))
}

async fn people(
    State(app): State<Shared>,
    c: WsCtx,
    axum::extract::Query(q): axum::extract::Query<std::collections::HashMap<String, String>>,
) -> Result<Json<Value>> {
    let wanted: Vec<String> = q
        .get("ids")
        .map(|s| {
            s.split(',')
                .map(|i| i.trim().to_owned())
                .filter(|i| !i.is_empty())
                .collect()
        })
        .unwrap_or_default();
    let items: Vec<Value> = service::people(&app, &c.identity, &c.workspace.id, &wanted)
        .await?
        .into_iter()
        .map(|p| json!({"principal": p.principal, "name": p.name, "email": p.email}))
        .collect();
    Ok(Json(json!({"items": items})))
}

async fn assign(State(app): State<Shared>, c: WsCtx, body: Bytes) -> Result<StatusCode> {
    let req: Assign = body_json(&body)?;
    let role = Role::parse(&req.role)
        .ok_or_else(|| Error::Invalid("role must be admin, user, analyst or viewer".into()))?;
    service::assign(&app, &c.identity, &c.workspace.id, &req.principal, role).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn unassign(State(app): State<Shared>, c: WsCtx) -> Result<StatusCode> {
    service::unassign(&app, &c.identity, &c.workspace.id, &param(&c, "principal")?).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn entitlements(State(app): State<Shared>, c: WsCtx) -> Result<Json<Value>> {
    let items: Vec<Value> = service::entitlements(&app, &c.identity, &c.workspace.id)
        .await?
        .into_iter()
        .map(|(p, e)| json!({"principal": p, "entitlement": e}))
        .collect();
    Ok(Json(
        json!({"items": items, "available": super::model::ENTITLEMENTS}),
    ))
}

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

fn service_principal(sp: &ServicePrincipal) -> Value {
    json!({"id": sp.id, "name": sp.name, "principal": sp.principal(), "created_by": sp.created_by, "created_ms": sp.created_ms})
}

/// Makes a service principal. Its token is in the answer, once.
async fn create_service_principal(
    State(app): State<Shared>,
    c: WsCtx,
    body: Bytes,
) -> Result<(StatusCode, Json<Value>)> {
    let req: Name = body_json(&body)?;
    let (sp, token) = principals::create(&app, &c.identity, &c.workspace.id, &req.name).await?;
    let mut shown = service_principal(&sp);
    shown["token"] = json!(token);
    Ok((StatusCode::CREATED, Json(shown)))
}

async fn service_principals(State(app): State<Shared>, c: WsCtx) -> Result<Json<Value>> {
    let items: Vec<Value> = principals::list(&app, &c.identity, &c.workspace.id)
        .await?
        .iter()
        .map(service_principal)
        .collect();
    Ok(Json(json!({"items": items})))
}

async fn renew_service_principal_token(State(app): State<Shared>, c: WsCtx) -> Result<Json<Value>> {
    let token = principals::rotate(&app, &c.identity, &c.workspace.id, &param(&c, "id")?).await?;
    Ok(Json(json!({"token": token})))
}

async fn delete_service_principal(State(app): State<Shared>, c: WsCtx) -> Result<StatusCode> {
    principals::delete(&app, &c.identity, &c.workspace.id, &param(&c, "id")?).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct GitSignIn {
    username: String,
    token: String,
}

async fn git_list(State(app): State<Shared>, c: WsCtx) -> Result<Json<Value>> {
    let items: Vec<Value> = git_credentials::list(&app, &c.identity, &c.workspace.id)
        .await?
        .iter()
        .map(|g| json!({"host": g.host, "username": g.username, "created_ms": g.created_ms}))
        .collect();
    Ok(Json(json!({"items": items, "hosts": app.git_hosts})))
}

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

async fn git_remove(State(app): State<Shared>, c: WsCtx) -> Result<StatusCode> {
    git_credentials::remove(&app, &c.identity, &c.workspace.id, &param(&c, "host")?).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn git_secret(State(app): State<Shared>, c: WsCtx) -> Result<Json<Value>> {
    let (username, token) =
        git_credentials::reveal(&app, &c.identity, &c.workspace.id, &param(&c, "host")?).await?;
    Ok(Json(json!({"username": username, "token": token})))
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
