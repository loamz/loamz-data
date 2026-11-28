//! Endpoints, provider keys and who may use them (proposal 0015). Everything here is a workspace admin's, except listing the endpoints one may
//! use. MLflow keeps the endpoints, model definitions and (encrypted) keys; this module turns its shapes into ours, adds what MLflow does not keep
//! (a description, access), checks the caller first, and writes an audit entry for each change. A caller who may not manage gets "not found".

use std::collections::HashMap;

use axum::{Json, body::Bytes, extract::State, http::StatusCode};
use reqwest::Method;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{
    ai::mlflow::{
        gateway_access,
        gateway_client::{call, enabled, not_set_up},
    },
    governance::{
        audit::{model::Who, service::Uow},
        context::WsCtx,
        orgs::model::valid_principal,
    },
    kernel::{
        error::{Error, Result},
        http::{Routes, json as body_json},
        state::{App, Shared},
    },
};

const API: &str = "api/3.0/mlflow/gateway";
const MAX_MODELS: usize = 8;

fn gone() -> Error {
    Error::NotFound("not found".into())
}

fn admin(c: &WsCtx) -> Result<()> {
    if c.standing.is_admin() {
        Ok(())
    } else {
        Err(gone())
    }
}

fn param<'a>(c: &'a WsCtx, name: &str) -> Result<&'a str> {
    c.params.get(name).map(String::as_str).ok_or_else(gone)
}

fn valid_name(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-.".contains(&b))
}

async fn audit(app: &App, c: &WsCtx, action: &str, what: &str) -> Result<()> {
    let mut uow = Uow::begin(app).await?;
    uow.audit(c.org(), &Who::of(&c.identity), action, what, "ok")
        .await?;
    uow.commit().await?;
    Ok(())
}

async fn mlflow(
    app: &App,
    ws: &str,
    method: Method,
    path: &str,
    query: &[(&str, &str)],
    body: Option<&Value>,
) -> Result<Value> {
    call(app, ws, method, &format!("{API}/{path}"), query, body).await
}

/// Every endpoint of the workspace, as MLflow says.
pub(super) async fn endpoints_of(app: &App, ws: &str) -> Result<Vec<Value>> {
    let listed = mlflow(app, ws, Method::GET, "endpoints/list", &[], None).await?;
    Ok(listed["endpoints"].as_array().cloned().unwrap_or_default())
}

async fn secrets_of(app: &App, ws: &str) -> Result<Vec<Value>> {
    let listed = mlflow(app, ws, Method::GET, "secrets/list", &[], None).await?;
    Ok(listed["secrets"].as_array().cloned().unwrap_or_default())
}

/// What an endpoint looks like to a person: what it calls, with what key (by name), and who may use it. Keys are never in it.
async fn view(app: &App, ws: &str, e: &Value) -> Result<Value> {
    let id = e["endpoint_id"].as_str().unwrap_or_default();
    let models: Vec<Value> = e["model_mappings"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|m| {
            json!({
                "provider": m["model_definition"]["provider"],
                "model": m["model_definition"]["model_name"],
                "secret": m["model_definition"]["secret_name"],
                "weight": m["weight"],
                "fallback_order": m["fallback_order"],
            })
        })
        .collect();
    let (description, kind) = gateway_access::meta(app, ws, id)
        .await?
        .unwrap_or_else(|| (String::new(), "chat".into()));
    Ok(json!({
        "id": id,
        "name": e["name"],
        "description": description,
        "kind": kind,
        "models": models,
        "used_by": gateway_access::principals(app, ws, id).await?.len(),
        "created_ms": e["created_at"],
    }))
}

async fn list(State(app): State<Shared>, c: WsCtx) -> Result<Json<Value>> {
    if !enabled(&app) {
        return Err(not_set_up());
    }
    let ws = c.workspace.id.as_str();
    let all = endpoints_of(&app, ws).await?;
    let ids: Vec<String> = all
        .iter()
        .filter_map(|e| e["endpoint_id"].as_str().map(str::to_owned))
        .collect();
    let may = gateway_access::usable_by_sides(&app, &c, &ids).await?;
    let mut items = Vec::new();
    for e in all {
        let id = e["endpoint_id"].as_str().unwrap_or_default();
        if may.iter().any(|m| m == id) {
            items.push(view(&app, ws, &e).await?);
        }
    }
    Ok(Json(json!({"items": items})))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NewModel {
    provider: String,
    model: String,
    secret: String,
    weight: Option<f64>,
    fallback_order: Option<i64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NewEndpoint {
    name: String,
    #[serde(default)]
    description: String,
    kind: Option<String>,
    models: Vec<NewModel>,
}

fn id_of(v: &Value, outer: &str, inner: &str) -> Result<String> {
    v[outer][inner]
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| Error::Internal("MLflow answered without an id".into()))
}

async fn create(
    State(app): State<Shared>,
    c: WsCtx,
    body: Bytes,
) -> Result<(StatusCode, Json<Value>)> {
    admin(&c)?;
    let req: NewEndpoint = body_json(&body)?;
    let ws = c.workspace.id.as_str();
    let kind = req.kind.as_deref().unwrap_or("chat");
    if !valid_name(&req.name)
        || req.description.len() > 500
        || !matches!(kind, "chat" | "embedding")
        || req.models.is_empty()
        || req.models.len() > MAX_MODELS
    {
        return Err(Error::Invalid(
            "an endpoint has a name of letters, digits, _ - and . (64 at most), a kind chat or embedding, and 1 to 8 models".into(),
        ));
    }
    let keys: HashMap<String, String> = secrets_of(&app, ws)
        .await?
        .iter()
        .filter_map(|s| {
            Some((
                s["secret_name"].as_str()?.to_owned(),
                s["secret_id"].as_str()?.to_owned(),
            ))
        })
        .collect();
    let mut made: Vec<String> = Vec::new();
    let mut configs = Vec::new();
    let result: Result<Value> = async {
        for (i, m) in req.models.iter().enumerate() {
            let secret_id = keys.get(&m.secret).ok_or_else(|| {
                Error::Invalid(format!("there is no provider key named {}", m.secret))
            })?;
            if m.provider.is_empty() || m.provider.len() > 32 || m.model.is_empty() || m.model.len() > 128 {
                return Err(Error::Invalid("a model needs a provider and a model name".into()));
            }
            let definition = mlflow(
                &app,
                ws,
                Method::POST,
                "model-definitions/create",
                &[],
                Some(&json!({"name": format!("{}-{}", req.name, i + 1), "secret_id": secret_id, "provider": m.provider, "model_name": m.model})),
            )
            .await?;
            let id = id_of(&definition, "model_definition", "model_definition_id")?;
            made.push(id.clone());
            let fallback = m.fallback_order.filter(|o| *o > 0);
            let mut config = json!({
                "model_definition_id": id,
                "linkage_type": if fallback.is_some() { "FALLBACK" } else { "PRIMARY" },
                "weight": m.weight.unwrap_or(1.0),
            });
            if let Some(order) = fallback {
                config["fallback_order"] = json!(order);
            }
            configs.push(config);
        }
        mlflow(&app, ws, Method::POST, "endpoints/create", &[], Some(&json!({"name": req.name, "model_configs": configs}))).await
    }
    .await;
    let endpoint = match result {
        Ok(v) => v,
        Err(e) => {
            // Take back what was made, so a refusal leaves nothing behind.
            for id in &made {
                let _ = mlflow(
                    &app,
                    ws,
                    Method::DELETE,
                    "model-definitions/delete",
                    &[],
                    Some(&json!({"model_definition_id": id})),
                )
                .await;
            }
            return Err(e);
        }
    };
    let id = id_of(&endpoint, "endpoint", "endpoint_id")?;
    gateway_access::set_meta(&app, ws, &id, &req.description, kind, &c.identity.subject).await?;
    audit(
        &app,
        &c,
        "gateway.endpoint.create",
        &format!("endpoint {}", req.name),
    )
    .await?;
    Ok((
        StatusCode::CREATED,
        Json(view(&app, ws, &endpoint["endpoint"]).await?),
    ))
}

async fn find(app: &App, ws: &str, id: &str) -> Result<Value> {
    endpoints_of(app, ws)
        .await?
        .into_iter()
        .find(|e| e["endpoint_id"] == id)
        .ok_or_else(gone)
}

async fn delete(State(app): State<Shared>, c: WsCtx) -> Result<StatusCode> {
    admin(&c)?;
    let ws = c.workspace.id.as_str();
    let id = param(&c, "id")?;
    let endpoint = find(&app, ws, id).await?;
    mlflow(
        &app,
        ws,
        Method::DELETE,
        "endpoints/delete",
        &[],
        Some(&json!({"endpoint_id": id})),
    )
    .await?;
    for m in endpoint["model_mappings"].as_array().into_iter().flatten() {
        if let Some(definition) = m["model_definition_id"].as_str() {
            let _ = mlflow(
                &app,
                ws,
                Method::DELETE,
                "model-definitions/delete",
                &[],
                Some(&json!({"model_definition_id": definition})),
            )
            .await;
        }
    }
    gateway_access::forget(&app, ws, id).await?;
    super::door::forget_synced(ws);
    audit(
        &app,
        &c,
        "gateway.endpoint.delete",
        &format!("endpoint {}", endpoint["name"].as_str().unwrap_or(id)),
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

// ---- provider keys: write-only

/// MLflow encrypts a stored key with a passphrase from its environment, and uses a published development one when there is none. This server
/// refuses to put a key there unless it was told (by reference to OpenBao) that a real one was set.
fn keys_are_encrypted(app: &App) -> Result<()> {
    if app.gateway_kek.is_some() {
        Ok(())
    } else {
        Err(Error::Unavailable(
            "provider keys are not stored until the gateway's key-encryption passphrase is set (LOAMZ_DATA_GATEWAY_KEK_REF)".into(),
        ))
    }
}

fn secret_view(s: &Value) -> Value {
    json!({
        "name": s["secret_name"],
        "provider": s["provider"],
        "api_base": s["auth_config"]["api_base"],
        "created_ms": s["created_at"],
        "last_used_ms": Value::Null,
    })
}

async fn list_secrets(State(app): State<Shared>, c: WsCtx) -> Result<Json<Value>> {
    admin(&c)?;
    let items: Vec<Value> = secrets_of(&app, &c.workspace.id)
        .await?
        .iter()
        .map(secret_view)
        .collect();
    Ok(Json(json!({"items": items})))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NewSecret {
    name: String,
    provider: String,
    api_key: String,
    api_base: Option<String>,
}

async fn create_secret(
    State(app): State<Shared>,
    c: WsCtx,
    body: Bytes,
) -> Result<(StatusCode, Json<Value>)> {
    admin(&c)?;
    keys_are_encrypted(&app)?;
    let req: NewSecret = body_json(&body)?;
    if !valid_name(&req.name)
        || req.provider.is_empty()
        || req.provider.len() > 32
        || req.api_key.len() < 8
        || req.api_key.len() > 4096
    {
        return Err(Error::Invalid(
            "a key has a name, a provider and a key of 8 characters or more".into(),
        ));
    }
    let mut payload = json!({"secret_name": req.name, "secret_value": {"api_key": req.api_key}, "provider": req.provider});
    if let Some(base) = req.api_base.as_deref().filter(|b| !b.is_empty()) {
        payload["auth_config"] = json!({"api_base": base});
    }
    let made = mlflow(
        &app,
        &c.workspace.id,
        Method::POST,
        "secrets/create",
        &[],
        Some(&payload),
    )
    .await?;
    audit(
        &app,
        &c,
        "gateway.secret.create",
        &format!("provider key {}", req.name),
    )
    .await?;
    Ok((StatusCode::CREATED, Json(secret_view(&made["secret"]))))
}

async fn secret_id(app: &App, ws: &str, name: &str) -> Result<String> {
    secrets_of(app, ws)
        .await?
        .iter()
        .find(|s| s["secret_name"] == name)
        .and_then(|s| s["secret_id"].as_str().map(str::to_owned))
        .ok_or_else(gone)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ChangeSecret {
    api_key: Option<String>,
    api_base: Option<String>,
}

async fn change_secret(State(app): State<Shared>, c: WsCtx, body: Bytes) -> Result<Json<Value>> {
    admin(&c)?;
    keys_are_encrypted(&app)?;
    let req: ChangeSecret = body_json(&body)?;
    let name = param(&c, "name")?;
    let ws = c.workspace.id.as_str();
    let id = secret_id(&app, ws, name).await?;
    let mut payload = json!({"secret_id": id});
    if let Some(key) = req.api_key.as_deref() {
        if key.len() < 8 || key.len() > 4096 {
            return Err(Error::Invalid("a key is 8 characters or more".into()));
        }
        payload["secret_value"] = json!({"api_key": key});
    }
    if let Some(base) = req.api_base.as_deref() {
        payload["auth_config"] = json!({"api_base": base});
    }
    let changed = mlflow(
        &app,
        ws,
        Method::POST,
        "secrets/update",
        &[],
        Some(&payload),
    )
    .await?;
    audit(
        &app,
        &c,
        "gateway.secret.update",
        &format!("provider key {name}"),
    )
    .await?;
    Ok(Json(secret_view(&changed["secret"])))
}

async fn delete_secret(State(app): State<Shared>, c: WsCtx) -> Result<StatusCode> {
    admin(&c)?;
    let name = param(&c, "name")?;
    let ws = c.workspace.id.as_str();
    let id = secret_id(&app, ws, name).await?;
    let in_use = endpoints_of(&app, ws).await?.iter().any(|e| {
        e["model_mappings"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|m| m["model_definition"]["secret_name"] == name)
    });
    if in_use {
        return Err(Error::Conflict("an endpoint still uses this key".into()));
    }
    mlflow(
        &app,
        ws,
        Method::DELETE,
        "secrets/delete",
        &[],
        Some(&json!({"secret_id": id})),
    )
    .await?;
    audit(
        &app,
        &c,
        "gateway.secret.delete",
        &format!("provider key {name}"),
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

// ---- who may use an endpoint

async fn get_access(State(app): State<Shared>, c: WsCtx) -> Result<Json<Value>> {
    admin(&c)?;
    let ws = c.workspace.id.as_str();
    let id = param(&c, "id")?;
    find(&app, ws, id).await?;
    let principals: Vec<Value> = gateway_access::principals(&app, ws, id)
        .await?
        .into_iter()
        .map(|p| json!({"principal": p, "can": "use"}))
        .collect();
    Ok(Json(json!({"principals": principals})))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Grant {
    principal: String,
    #[serde(default)]
    can: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Access {
    principals: Vec<Grant>,
}

async fn put_access(State(app): State<Shared>, c: WsCtx, body: Bytes) -> Result<Json<Value>> {
    admin(&c)?;
    let req: Access = body_json(&body)?;
    let ws = c.workspace.id.as_str();
    let id = param(&c, "id")?;
    let endpoint = find(&app, ws, id).await?;
    let mut principals: Vec<String> = Vec::new();
    for g in &req.principals {
        if g.can.as_deref().is_some_and(|can| can != "use")
            || !valid_principal(&g.principal)
            || !(g.principal.starts_with("user:")
                || g.principal.starts_with("group:")
                || g.principal.starts_with("sp:"))
        {
            return Err(Error::Invalid(
                "access is given as use to user:<id>, group:<name> or sp:<client> (an agents service acts only where it is given access too)".into(),
            ));
        }
        if !principals.contains(&g.principal) {
            principals.push(g.principal.clone());
        }
    }
    if principals.len() > 200 {
        return Err(Error::Invalid(
            "at most 200 people and groups per endpoint".into(),
        ));
    }
    gateway_access::replace(&app, ws, id, &principals, &c.identity.subject).await?;
    super::door::forget_synced(ws);
    audit(
        &app,
        &c,
        "gateway.endpoint.access",
        &format!("endpoint {}", endpoint["name"].as_str().unwrap_or(id)),
    )
    .await?;
    get_access(State(app), c).await
}

#[must_use]
pub fn routes() -> Routes {
    Routes::new()
        .get("/api/v1/workspaces/{ws}/gateway/endpoints", list)
        .post("/api/v1/workspaces/{ws}/gateway/endpoints", create)
        .delete("/api/v1/workspaces/{ws}/gateway/endpoints/{id}", delete)
        .get(
            "/api/v1/workspaces/{ws}/gateway/endpoints/{id}/access",
            get_access,
        )
        .put(
            "/api/v1/workspaces/{ws}/gateway/endpoints/{id}/access",
            put_access,
        )
        .get("/api/v1/workspaces/{ws}/gateway/secrets", list_secrets)
        .post("/api/v1/workspaces/{ws}/gateway/secrets", create_secret)
        .put(
            "/api/v1/workspaces/{ws}/gateway/secrets/{name}",
            change_secret,
        )
        .delete(
            "/api/v1/workspaces/{ws}/gateway/secrets/{name}",
            delete_secret,
        )
}
