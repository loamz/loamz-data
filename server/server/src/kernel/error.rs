//! One error type for the whole server, turned into an RFC 9457 `application/problem+json` answer in one place.

use axum::{
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use serde_json::json;

/// A permission refusal, kept apart so the audit trail can record it.
#[derive(Debug)]
pub struct Denied {
    pub action: &'static str,
    pub target: String,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Invalid(String),
    #[error("sign in required")]
    Unauthorized,
    #[error("{0}")]
    NotFound(String),
    #[error("you do not have permission to do that")]
    Denied(Denied),
    #[error("{0}")]
    Conflict(String),
    #[error("{0}")]
    Unsupported(String),
    #[error("credential generation changed")]
    Precondition,
    #[error("the file is larger than the limit")]
    TooLarge,
    #[error("{0}")]
    TooManyRequests(String),
    #[error("too many requests; try again in {0} seconds")]
    RateLimited(u64),
    /// A part of the system this call depends on is not connected (for example, the directory of people).
    #[error("{0}")]
    Unavailable(String),
    #[error("{0}")]
    GatewayTimeout(String),
    /// The detail is logged, never sent: it may name tables or paths.
    #[error("something went wrong on our side")]
    Internal(String),
}

pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    pub(crate) fn status(&self) -> StatusCode {
        match self {
            Self::Invalid(_) => StatusCode::BAD_REQUEST,
            Self::Unauthorized => StatusCode::UNAUTHORIZED,
            Self::NotFound(_) => StatusCode::NOT_FOUND,
            Self::Denied(_) => StatusCode::FORBIDDEN,
            Self::Conflict(_) => StatusCode::CONFLICT,
            Self::Unsupported(_) => StatusCode::UNPROCESSABLE_ENTITY,
            Self::Precondition => StatusCode::PRECONDITION_FAILED,
            Self::TooLarge => StatusCode::PAYLOAD_TOO_LARGE,
            Self::TooManyRequests(_) | Self::RateLimited(_) => StatusCode::TOO_MANY_REQUESTS,
            Self::Unavailable(_) => StatusCode::SERVICE_UNAVAILABLE,
            Self::GatewayTimeout(_) => StatusCode::GATEWAY_TIMEOUT,
            Self::Internal(_) => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }
}

impl IntoResponse for Error {
    fn into_response(self) -> Response {
        if let Self::Internal(detail) = &self {
            tracing::error!(detail, "internal error");
        }
        let status = self.status();
        let body = json!({
            "type": "about:blank",
            "title": status.canonical_reason().unwrap_or("Error"),
            "status": status.as_u16(),
            "detail": self.to_string(),
        });
        let mut response = (
            status,
            [(header::CONTENT_TYPE, "application/problem+json")],
            body.to_string(),
        )
            .into_response();
        if let Self::RateLimited(seconds) = self
            && let Ok(value) = header::HeaderValue::from_str(&seconds.to_string())
        {
            response.headers_mut().insert(header::RETRY_AFTER, value);
        }
        response
    }
}

impl From<sqlx::Error> for Error {
    fn from(e: sqlx::Error) -> Self {
        Self::Internal(format!("database: {e}"))
    }
}

impl From<loamz_lake::sql::DbError> for Error {
    fn from(e: loamz_lake::sql::DbError) -> Self {
        Self::Internal(e.to_string())
    }
}

impl From<loamz_lake::files::FileError> for Error {
    fn from(e: loamz_lake::files::FileError) -> Self {
        use loamz_lake::files::FileError as F;
        match e {
            F::BadPath(why) => Self::Invalid(format!("that path is not allowed ({why})")),
            F::NotFound => Self::NotFound("no such file".into()),
            F::TooLarge => Self::TooLarge,
            F::Io(e) => Self::Internal(format!("files: {e}")),
        }
    }
}

/// An error as the Iceberg REST catalog specification words it, for the routes that Iceberg clients call: they read
/// `{"error": {"message", "type", "code"}}` and nothing else.
#[derive(Debug)]
pub struct Catalog(pub Error);

impl From<Error> for Catalog {
    fn from(e: Error) -> Self {
        Self(e)
    }
}

impl IntoResponse for Catalog {
    fn into_response(self) -> Response {
        let status = self.0.status();
        let kind = match &self.0 {
            Error::Invalid(_) | Error::TooLarge | Error::Precondition | Error::Unsupported(_) => {
                "BadRequestException"
            }
            Error::TooManyRequests(_) | Error::RateLimited(_) => "TooManyRequestsException",
            Error::Unauthorized => "NotAuthorizedException",
            Error::NotFound(_) => "NoSuchTableException",
            Error::Denied(_) => "ForbiddenException",
            Error::Conflict(_) => "CommitFailedException",
            Error::Unavailable(_) => "ServiceUnavailableException",
            Error::GatewayTimeout(_) => "GatewayTimeoutException",
            Error::Internal(_) => "ServiceFailureException",
        };
        if let Error::Internal(detail) = &self.0 {
            tracing::error!(detail, "internal error");
        }
        let body = json!({"error": {"message": self.0.to_string(), "type": kind, "code": status.as_u16()}});
        (
            status,
            [(header::CONTENT_TYPE, "application/json")],
            body.to_string(),
        )
            .into_response()
    }
}
