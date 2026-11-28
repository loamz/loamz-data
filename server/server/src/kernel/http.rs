//! The edge: the caller extractor, and a route table that also remembers every path it serves, so a test can hold the
//! router and the `OpenAPI` document to each other.

use axum::{
    Router,
    body::{Body, to_bytes},
    extract::State,
    handler::Handler,
    http::{Method, Request, header},
    middleware::Next,
    response::{IntoResponse, Response},
    routing::{delete, get, patch, post, put},
};

use super::{error::Error, state::Shared};

/// Bounds JSON and other ordinary request bodies while leaving volume uploads on their larger streaming limit.
pub async fn limit_body(State(app): State<Shared>, req: Request<Body>, next: Next) -> Response {
    let path = req.uri().path();
    let volume_upload =
        req.method() == Method::PUT && path.contains("/volumes/") && path.contains("/files/");
    // An MLflow run's file is streamed too; its own handler bounds it (256 MiB, and the length it was sent with).
    let artifact_upload =
        req.method() == Method::PUT && path.contains("/mlflow-artifacts/artifacts/");
    // A file written over WebDAV is streamed too, with the volume limit.
    let dav_upload = req.method() == Method::PUT && path.contains("/dav/");
    let volume_upload = volume_upload || dav_upload;
    let upload = volume_upload || artifact_upload;
    // Agent result JSON can contain a 4 MiB value whose string encoding needs escaping.
    let agent_result = req.method() == Method::POST
        && path.starts_with("/api/v1/agent/runs/")
        && path.ends_with("/complete");
    let relay_limit = if req.method() == Method::POST {
        match path.split('/').collect::<Vec<_>>().as_slice() {
            [
                "",
                "api",
                "v1",
                "workspaces",
                _,
                "serving",
                _,
                "invocations",
            ] => Some(4 * 1024 * 1024),
            ["", "api", "v1", "agent", "serve", _, "respond", _] => Some(4 * 1024 * 1024 + 4096),
            _ => None,
        }
    } else {
        None
    };
    let limit = if let Some(limit) = relay_limit {
        limit
    } else if agent_result {
        32 * 1024 * 1024
    } else if volume_upload {
        app.max_upload
    } else if artifact_upload {
        u64::MAX
    } else {
        u64::try_from(app.max_json_body_bytes).unwrap_or(u64::MAX)
    };
    if req
        .headers()
        .get(header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<u64>().ok())
        .is_some_and(|length| length > limit)
    {
        return Error::TooLarge.into_response();
    }
    if upload {
        return next.run(req).await;
    }
    let (parts, body) = req.into_parts();
    let Ok(bytes) = to_bytes(body, usize::try_from(limit).unwrap_or(usize::MAX)).await else {
        return Error::TooLarge.into_response();
    };
    next.run(Request::from_parts(parts, Body::from(bytes)))
        .await
}

#[derive(Default)]
pub struct Routes {
    router: Router<Shared>,
    seen: Vec<(&'static str, String)>,
}

impl Routes {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    #[must_use]
    pub fn get<H: Handler<T, Shared>, T: 'static>(mut self, path: &str, h: H) -> Self {
        self.router = self.router.route(path, get(h));
        self.seen.push(("GET", path.to_owned()));
        self
    }

    #[must_use]
    pub fn post<H: Handler<T, Shared>, T: 'static>(mut self, path: &str, h: H) -> Self {
        self.router = self.router.route(path, post(h));
        self.seen.push(("POST", path.to_owned()));
        self
    }

    #[must_use]
    pub fn put<H: Handler<T, Shared>, T: 'static>(mut self, path: &str, h: H) -> Self {
        self.router = self.router.route(path, put(h));
        self.seen.push(("PUT", path.to_owned()));
        self
    }

    #[must_use]
    pub fn patch<H: Handler<T, Shared>, T: 'static>(mut self, path: &str, h: H) -> Self {
        self.router = self.router.route(path, patch(h));
        self.seen.push(("PATCH", path.to_owned()));
        self
    }

    #[must_use]
    pub fn delete<H: Handler<T, Shared>, T: 'static>(mut self, path: &str, h: H) -> Self {
        self.router = self.router.route(path, delete(h));
        self.seen.push(("DELETE", path.to_owned()));
        self
    }

    #[must_use]
    pub fn merge(mut self, other: Self) -> Self {
        self.router = self.router.merge(other.router);
        self.seen.extend(other.seen);
        self
    }

    /// One handler for every method at a path (`WebDAV` has methods the router has no name for). `methods` are the ones the document lists.
    #[must_use]
    pub fn any_of<H: Handler<T, Shared>, T: 'static>(
        mut self,
        path: &str,
        methods: &[&'static str],
        h: H,
    ) -> Self {
        self.router = self.router.route(path, axum::routing::any(h));
        for m in methods {
            self.seen.push((m, path.to_owned()));
        }
        self
    }

    pub fn into_parts(self) -> (Router<Shared>, Vec<(&'static str, String)>) {
        (self.router, self.seen)
    }
}

/// Reads a JSON request body, answering a bad one with a problem document like every other error (axum's own extractor
/// would answer with plain text).
///
/// # Errors
/// `Invalid` if the body is not the JSON this call expects.
pub fn json<T: serde::de::DeserializeOwned>(body: &[u8]) -> Result<T, Error> {
    serde_json::from_slice(body)
        .map_err(|e| Error::Invalid(format!("the request body is not valid: {e}")))
}
