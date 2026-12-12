//! What every area's `OpenAPI` annotations share, and how the generated operations land in the committed document.
//!
//! The document is made from the handlers' own `#[utoipa::path]` annotations and the types they name, so a route cannot be added
//! without saying what it takes and what it answers. While areas are being moved over, `overlay` puts each generated operation
//! over the hand-written one at the same method and path (and adds the schemas it names); when none is left to move,
//! `specs/data/v1/openapi.yaml` is only a build output.

use utoipa::{IntoResponses, ToSchema};
use yaml_serde::{Mapping, Value};

/// An RFC 9457 problem document: how every refusal and failure is answered.
#[derive(serde::Serialize, ToSchema)]
pub struct Problem {
    /// A URI naming the kind of problem (`about:blank` when the status says it all).
    pub r#type: String,
    pub title: String,
    pub status: u16,
    pub detail: String,
}

/// The refusals any call on a signed-in route can answer with. Listed in `responses(..., Signed)`.
#[derive(IntoResponses)]
pub enum Signed {
    /// No valid token.
    #[response(status = 401, content_type = "application/problem+json")]
    Unauthorized(Problem),
    /// The caller may not see it, or it does not exist: the same answer, so nothing is revealed.
    #[response(status = 404, content_type = "application/problem+json")]
    NotFound(Problem),
}

/// A call that also refuses with 403 (the caller can see it but lacks the role) and 400 (the request is not valid).
#[derive(IntoResponses)]
pub enum Changes {
    /// The request is not valid.
    #[response(status = 400, content_type = "application/problem+json")]
    Invalid(Problem),
    /// The caller lacks the permission.
    #[response(status = 403, content_type = "application/problem+json")]
    Denied(Problem),
}

fn key(s: &str) -> Value {
    Value::String(s.to_owned())
}

const METHODS: [&str; 5] = ["get", "put", "post", "delete", "patch"];

/// Puts every operation of `generated` over the one at the same method and path in `committed`, and every schema it names into
/// `components.schemas`. Returns how many operations were replaced or added.
///
/// # Panics
/// If either document is not an object at its top (a document this crate made is).
pub fn overlay(committed: &mut Value, generated: &Value) -> usize {
    let mut moved = 0;
    let (Some(into), Some(from)) = (committed.as_mapping_mut(), generated.as_mapping()) else {
        return 0;
    };
    if let Some(paths) = from.get("paths").and_then(Value::as_mapping) {
        let target = into
            .entry(key("paths"))
            .or_insert_with(|| Value::Mapping(Mapping::new()))
            .as_mapping_mut();
        if let Some(target) = target {
            for (path, item) in paths {
                let slot = target
                    .entry(path.clone())
                    .or_insert_with(|| Value::Mapping(Mapping::new()));
                let Some(slot) = slot.as_mapping_mut() else {
                    continue;
                };
                for method in METHODS {
                    if let Some(op) = item.get(method) {
                        slot.insert(key(method), op.clone());
                        moved += 1;
                    }
                }
            }
        }
    }
    for part in ["schemas", "responses"] {
        let Some(named) = from
            .get("components")
            .and_then(|c| c.get(part))
            .and_then(Value::as_mapping)
        else {
            continue;
        };
        let components = into
            .entry(key("components"))
            .or_insert_with(|| Value::Mapping(Mapping::new()))
            .as_mapping_mut();
        if let Some(components) = components {
            let target = components
                .entry(key(part))
                .or_insert_with(|| Value::Mapping(Mapping::new()))
                .as_mapping_mut();
            if let Some(target) = target {
                for (name, schema) in named {
                    target.insert(name.clone(), schema.clone());
                }
            }
        }
    }
    moved
}

/// The operations in `document` that still have no `operationId`: those not yet moved to annotations. One marked `x-internal: true` is
/// not part of the public API (the doors to embedded tools, `WebDAV`, streams) and stays as written.
#[must_use]
pub fn unmoved(document: &Value) -> Vec<(String, String)> {
    let mut left = Vec::new();
    if let Some(paths) = document.get("paths").and_then(Value::as_mapping) {
        for (path, item) in paths {
            for method in METHODS {
                if let Some(op) = item.get(method)
                    && op.get("operationId").is_none()
                    && op.get("x-internal").and_then(Value::as_bool) != Some(true)
                {
                    left.push((
                        method.to_uppercase(),
                        path.as_str().unwrap_or_default().to_owned(),
                    ));
                }
            }
        }
    }
    left
}
