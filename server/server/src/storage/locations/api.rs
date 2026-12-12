use axum::{
    Json,
    body::Bytes,
    extract::{ConnectInfo, State},
    http::{HeaderMap, StatusCode},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use utoipa::{OpenApi, ToSchema};

use super::{
    model::{Credential, Location},
    service::{self, NewCredential, NewLocation},
};
use crate::{
    governance::context::WsCtx,
    kernel::{
        error::{Error, Result},
        http::{Routes, json as body_json},
        openapi::Problem,
        state::Shared,
    },
};

/// Keeps credential metadata, denials and errors out of caches.
pub async fn no_store(
    request: axum::extract::Request,
    next: axum::middleware::Next,
) -> axum::response::Response {
    let path = request.uri().path();
    let credential_route =
        path.starts_with("/api/v1/workspaces/") && path.contains("/storage/credentials");
    let mut response = next.run(request).await;
    if credential_route {
        response.headers_mut().insert(
            axum::http::header::CACHE_CONTROL,
            axum::http::HeaderValue::from_static("no-store"),
        );
    }
    response
}

fn safe_transport(
    peer: Option<std::net::SocketAddr>,
    forwarded: Option<&str>,
    trusted: Option<std::net::IpAddr>,
    dev: bool,
) -> bool {
    peer.is_some_and(|p| {
        (dev && p.ip().is_loopback()) || (Some(p.ip()) == trusted && forwarded == Some("https"))
    })
}

fn require_tls(
    app: &Shared,
    peer: ConnectInfo<std::net::SocketAddr>,
    headers: &HeaderMap,
) -> Result<()> {
    let forwarded = if headers.get_all("x-forwarded-proto").iter().count() == 1 {
        headers
            .get("x-forwarded-proto")
            .and_then(|h| h.to_str().ok())
    } else {
        None
    };
    if safe_transport(
        Some(peer.0),
        forwarded,
        app.storage_tls_proxy,
        app.storage_allow_http_dev,
    ) {
        Ok(())
    } else {
        Err(Error::Invalid(
            "a trusted TLS connection is required".into(),
        ))
    }
}

fn param(c: &WsCtx, name: &str) -> Result<String> {
    c.params
        .get(name)
        .cloned()
        .ok_or_else(|| Error::Internal(format!("the route has no {name}")))
}

#[derive(Serialize, ToSchema)]
struct StorageCredential {
    id: String,
    name: String,
    provider: String,
    endpoint: String,
    region: String,
    generation: i64,
    created_by: String,
    created_ms: i64,
}

#[derive(Serialize, ToSchema)]
struct StorageCredentials {
    items: Vec<StorageCredential>,
}

#[derive(Serialize, ToSchema)]
struct StorageLocation {
    id: String,
    name: String,
    credential_id: String,
    bucket: String,
    prefix: String,
    created_by: String,
    created_ms: i64,
}

#[derive(Serialize, ToSchema)]
struct StorageLocations {
    items: Vec<StorageLocation>,
}

#[derive(Serialize, ToSchema)]
struct CredentialStatus {
    status: &'static str,
    generation: i64,
}

fn credential(c: &Credential) -> StorageCredential {
    StorageCredential {
        id: c.id.clone(),
        name: c.name.clone(),
        provider: c.provider.clone(),
        endpoint: c.endpoint.clone(),
        region: c.region.clone(),
        generation: c.generation,
        created_by: c.created_by.clone(),
        created_ms: c.created_ms,
    }
}

fn location(l: &Location) -> StorageLocation {
    StorageLocation {
        id: l.id.clone(),
        name: l.name.clone(),
        credential_id: l.credential_id.clone(),
        bucket: l.bucket.clone(),
        prefix: l.prefix.clone(),
        created_by: l.created_by.clone(),
        created_ms: l.created_ms,
    }
}

/// The write-only key material accepted by a `RustFS` credential.
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[allow(dead_code)]
struct StorageSecret {
    kind: StorageSecretKind,
    #[schema(write_only)]
    access_key_id: String,
    #[schema(write_only)]
    secret_access_key: String,
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
enum StorageSecretKind {
    Sts,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct NewStorageCredential {
    name: String,
    provider: String,
    endpoint: String,
    #[serde(default)]
    region: String,
    #[schema(value_type = StorageSecret, write_only)]
    secret: Value,
}

#[utoipa::path(
    post, path = "/api/v1/workspaces/{ws}/storage/credentials", operation_id = "storage_create_credential", tag = "storage", params(("ws" = String, Path, description = "A workspace id.")), request_body = NewStorageCredential,
    summary = "Create a storage credential with a write-only secret. Workspace admins.",
    responses((status = 201, description = "Credential created", body = StorageCredential), (status = 400, description = "The request is not valid.", body = Problem, content_type = "application/problem+json"), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"), (status = 409, description = "The change conflicts with current state.", body = Problem, content_type = "application/problem+json"), (status = 422, description = "The request did not complete.", body = Problem, content_type = "application/problem+json"), (status = 503, description = "The service is not available.", body = Problem, content_type = "application/problem+json"))
)]
async fn create_credential(
    State(app): State<Shared>,
    c: WsCtx,
    peer: ConnectInfo<std::net::SocketAddr>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<(StatusCode, Json<StorageCredential>)> {
    require_tls(&app, peer, &headers)?;
    service::authorize_credential(&app, &c.identity, &c.workspace.id).await?;
    if body.len() > 32768 {
        return Err(Error::TooLarge);
    }
    let req: NewStorageCredential = serde_json::from_slice(&body)
        .map_err(|_| Error::Invalid("invalid credential body".into()))?;
    let made = service::create_credential(
        &app,
        &c.identity,
        &c.workspace.id,
        NewCredential {
            name: req.name,
            provider: req.provider,
            endpoint: req.endpoint,
            region: req.region,
            secret: req.secret,
        },
    )
    .await?;
    Ok((StatusCode::CREATED, Json(credential(&made))))
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/storage/credentials/{id}", operation_id = "storage_get_credential", tag = "storage", params(("ws" = String, Path, description = "A workspace id."), ("id" = String, Path)),
    summary = "Read non-secret credential metadata.",
    responses((status = 200, description = "Credential metadata", body = StorageCredential, headers(("ETag" = String, description = "The quoted credential generation."))), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"))
)]
async fn get_credential(
    State(app): State<Shared>,
    c: WsCtx,
    peer: ConnectInfo<std::net::SocketAddr>,
    headers: HeaderMap,
) -> Result<(HeaderMap, Json<StorageCredential>)> {
    require_tls(&app, peer, &headers)?;
    let found = service::credential(&app, &c.identity, &c.workspace.id, &param(&c, "id")?).await?;
    let mut headers = HeaderMap::new();
    let etag = axum::http::HeaderValue::from_str(&format!("\"{}\"", found.generation))
        .map_err(|_| Error::Internal("invalid credential generation".into()))?;
    headers.insert(axum::http::header::ETAG, etag);
    Ok((headers, Json(credential(&found))))
}

#[utoipa::path(
    put, path = "/api/v1/workspaces/{ws}/storage/credentials/{id}/secret", operation_id = "storage_rotate_credential", tag = "storage", params(("ws" = String, Path, description = "A workspace id."), ("id" = String, Path), ("If-Match" = String, Header, description = "The strong ETag returned by GET.")), request_body = StorageSecret,
    summary = "Replace the complete secret if the generation matches.",
    responses((status = 204, description = "Secret replaced"), (status = 400, description = "The request is not valid.", body = Problem, content_type = "application/problem+json"), (status = 413, description = "The request did not complete.", body = Problem, content_type = "application/problem+json"), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"), (status = 412, description = "The request did not complete.", body = Problem, content_type = "application/problem+json"), (status = 503, description = "The service is not available.", body = Problem, content_type = "application/problem+json"))
)]
async fn rotate_credential(
    State(app): State<Shared>,
    c: WsCtx,
    peer: ConnectInfo<std::net::SocketAddr>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<StatusCode> {
    require_tls(&app, peer, &headers)?;
    let id = param(&c, "id")?;
    service::credential(&app, &c.identity, &c.workspace.id, &id).await?;
    if body.len() > 32768 {
        return Err(Error::TooLarge);
    }
    let expected = headers
        .get("if-match")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix('"').and_then(|v| v.strip_suffix('"')))
        .and_then(|v| v.parse::<i64>().ok())
        .filter(|v| *v > 0)
        .ok_or_else(|| Error::Invalid("if-match must be a generation".into()))?;
    let secret: Value = serde_json::from_slice(&body)
        .map_err(|_| Error::Invalid("invalid credential body".into()))?;
    service::rotate_credential(&app, &c.identity, &c.workspace.id, &id, expected, secret).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct CheckCredential {
    location_id: String,
}

#[utoipa::path(
    post, path = "/api/v1/workspaces/{ws}/storage/credentials/{id}/check", operation_id = "storage_check_credential", tag = "storage", params(("ws" = String, Path, description = "A workspace id."), ("id" = String, Path)), request_body = CheckCredential,
    summary = "Check a location without returning the credential.",
    responses((status = 200, description = "Usable, denied or unavailable at the checked generation", body = CredentialStatus), (status = 400, description = "The request is not valid.", body = Problem, content_type = "application/problem+json"), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"), (status = 413, description = "The request did not complete.", body = Problem, content_type = "application/problem+json"), (status = 422, description = "The request did not complete.", body = Problem, content_type = "application/problem+json"))
)]
async fn check_credential(
    State(app): State<Shared>,
    c: WsCtx,
    peer: ConnectInfo<std::net::SocketAddr>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<(StatusCode, Json<CredentialStatus>)> {
    require_tls(&app, peer, &headers)?;
    let id = param(&c, "id")?;
    service::credential(&app, &c.identity, &c.workspace.id, &id).await?;
    if body.len() > 4096 {
        return Err(Error::TooLarge);
    }
    let req: CheckCredential =
        serde_json::from_slice(&body).map_err(|_| Error::Invalid("invalid check body".into()))?;
    let (generation, status) =
        service::check_credential(&app, &c.identity, &c.workspace.id, &id, &req.location_id)
            .await?;
    Ok((
        StatusCode::OK,
        Json(CredentialStatus { status, generation }),
    ))
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/storage/credentials", operation_id = "storage_credentials", tag = "storage", params(("ws" = String, Path, description = "A workspace id.")),
    summary = "List storage credentials without secret material. Workspace admins.",
    responses((status = 200, description = "Credential metadata", body = StorageCredentials), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"))
)]
async fn credentials(
    State(app): State<Shared>,
    c: WsCtx,
    peer: ConnectInfo<std::net::SocketAddr>,
    headers: HeaderMap,
) -> Result<Json<StorageCredentials>> {
    require_tls(&app, peer, &headers)?;
    let items = service::credentials(&app, &c.identity, &c.workspace.id)
        .await?
        .iter()
        .map(credential)
        .collect();
    Ok(Json(StorageCredentials { items }))
}

#[utoipa::path(
    delete, path = "/api/v1/workspaces/{ws}/storage/credentials/{id}", operation_id = "storage_delete_credential", tag = "storage", params(("ws" = String, Path, description = "A workspace id."), ("id" = String, Path)),
    summary = "Remove a credential no location uses.",
    responses((status = 204, description = "Done"), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"), (status = 409, description = "The change conflicts with current state.", body = Problem, content_type = "application/problem+json"), (status = 503, description = "The service is not available.", body = Problem, content_type = "application/problem+json"))
)]
async fn delete_credential(
    State(app): State<Shared>,
    c: WsCtx,
    peer: ConnectInfo<std::net::SocketAddr>,
    headers: HeaderMap,
) -> Result<StatusCode> {
    require_tls(&app, peer, &headers)?;
    service::delete_credential(&app, &c.identity, &c.workspace.id, &param(&c, "id")?).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, ToSchema)]
struct NewStorageLocation {
    name: String,
    credential_id: String,
    bucket: String,
    /// A folder in the bucket, with no leading or trailing slash; empty is the whole bucket.
    #[serde(default)]
    prefix: String,
}

#[utoipa::path(
    post, path = "/api/v1/workspaces/{ws}/storage/locations", operation_id = "storage_create_location", tag = "storage", params(("ws" = String, Path, description = "A workspace id.")), request_body = NewStorageLocation,
    summary = "Approve a bucket or a prefix of one. It may overlap no other location of the installation. Workspace admins.",
    responses((status = 201, description = "Created", body = StorageLocation), (status = 400, description = "The request is not valid.", body = Problem, content_type = "application/problem+json"), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 403, description = "The caller lacks permission.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"), (status = 409, description = "The change conflicts with current state.", body = Problem, content_type = "application/problem+json"))
)]
async fn create_location(
    State(app): State<Shared>,
    c: WsCtx,
    body: Bytes,
) -> Result<(StatusCode, Json<StorageLocation>)> {
    let req: NewStorageLocation = body_json(&body)?;
    let made = service::create_location(
        &app,
        &c.identity,
        &c.workspace.id,
        NewLocation {
            name: req.name,
            credential_id: req.credential_id,
            bucket: req.bucket,
            prefix: req.prefix,
        },
    )
    .await?;
    Ok((StatusCode::CREATED, Json(location(&made))))
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/storage/locations", operation_id = "storage_locations", tag = "storage", params(("ws" = String, Path, description = "A workspace id.")),
    summary = "The buckets and prefixes this workspace may use. Workspace admins.",
    responses((status = 200, description = "OK", body = StorageLocations), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 403, description = "The caller lacks permission.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"))
)]
async fn locations(State(app): State<Shared>, c: WsCtx) -> Result<Json<StorageLocations>> {
    let items = service::locations(&app, &c.identity, &c.workspace.id)
        .await?
        .iter()
        .map(location)
        .collect();
    Ok(Json(StorageLocations { items }))
}

#[utoipa::path(
    delete, path = "/api/v1/workspaces/{ws}/storage/locations/{id}", operation_id = "storage_delete_location", tag = "storage", params(("ws" = String, Path, description = "A workspace id."), ("id" = String, Path)),
    summary = "Remove a location.",
    responses((status = 204, description = "Done"), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 403, description = "The caller lacks permission.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not found.", body = Problem, content_type = "application/problem+json"))
)]
async fn delete_location(State(app): State<Shared>, c: WsCtx) -> Result<StatusCode> {
    service::delete_location(&app, &c.identity, &c.workspace.id, &param(&c, "id")?).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[must_use]
pub fn routes() -> Routes {
    Routes::new()
        .get("/api/v1/workspaces/{ws}/storage/credentials", credentials)
        .post(
            "/api/v1/workspaces/{ws}/storage/credentials",
            create_credential,
        )
        .get(
            "/api/v1/workspaces/{ws}/storage/credentials/{id}",
            get_credential,
        )
        .post(
            "/api/v1/workspaces/{ws}/storage/credentials/{id}/check",
            check_credential,
        )
        .put(
            "/api/v1/workspaces/{ws}/storage/credentials/{id}/secret",
            rotate_credential,
        )
        .delete(
            "/api/v1/workspaces/{ws}/storage/credentials/{id}",
            delete_credential,
        )
        .get("/api/v1/workspaces/{ws}/storage/locations", locations)
        .post("/api/v1/workspaces/{ws}/storage/locations", create_location)
        .delete(
            "/api/v1/workspaces/{ws}/storage/locations/{id}",
            delete_location,
        )
}

#[cfg(test)]
mod transport_tests {
    use super::*;
    #[test]
    fn only_trusted_tls_proxy_or_explicit_dev_is_accepted() {
        let trusted = "10.0.0.2".parse().ok();
        let right = "10.0.0.2:5000".parse().ok();
        let wrong = "10.0.0.3:5000".parse().ok();
        assert!(safe_transport(right, Some("https"), trusted, false));
        assert!(!safe_transport(wrong, Some("https"), trusted, false));
        assert!(!safe_transport(right, Some("http"), trusted, false));
        assert!(!safe_transport(None, Some("https"), trusted, false));
        assert!(safe_transport(
            "127.0.0.1:5000".parse().ok(),
            None,
            None,
            true
        ));
        assert!(!safe_transport(None, None, None, true));
    }
}

/// This area's part of the `OpenAPI` document.
#[derive(OpenApi)]
#[openapi(
    paths(
        credentials,
        create_credential,
        get_credential,
        delete_credential,
        check_credential,
        rotate_credential,
        locations,
        create_location,
        delete_location
    ),
    components(schemas(Problem))
)]
pub struct Doc;
