//! The API's error type and its JSON representation.
//!
//! Internal failures are logged with the request id and answered with a generic message:
//! database errors, file paths and other internals never reach the client.

use axum::Json;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::Serialize;

/// One invalid input field.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct FieldError {
    /// Field name as in the request.
    pub field: &'static str,
    /// What is wrong.
    pub message: String,
}

/// Every error an endpoint can return.
#[derive(Debug, thiserror::Error)]
pub enum ApiError {
    /// 400: the body is not valid JSON or has the wrong shape.
    #[error("invalid request body")]
    BadRequest(String),
    /// 413: the body exceeds the size limit.
    #[error("request body too large")]
    PayloadTooLarge,
    /// 422: semantic validation failed.
    #[error("validation failed")]
    Validation(Vec<FieldError>),
    /// 401: missing, invalid or expired credentials.
    #[error("authentication required")]
    Unauthorized,
    /// 403: authenticated but not allowed.
    #[error("not allowed")]
    Forbidden,
    /// 404: absent, or not visible to this user.
    #[error("not found")]
    NotFound,
    /// 409: conflicts with the current state.
    #[error("{0}")]
    Conflict(&'static str),
    /// 429: rate limited.
    #[error("too many requests")]
    RateLimited {
        /// Seconds until a retry can succeed.
        retry_after_secs: u64,
    },
    /// 503: a dependency is saturated or down.
    #[error("service temporarily unavailable")]
    Unavailable,
    /// 500: anything unexpected. The cause is logged, not returned.
    #[error("internal error")]
    Internal(#[source] anyhow::Error),
}

#[derive(Serialize)]
struct Body<'a> {
    error: Inner<'a>,
}

#[derive(Serialize)]
struct Inner<'a> {
    code: &'static str,
    message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    fields: Option<&'a [FieldError]>,
}

impl ApiError {
    fn parts(&self) -> (StatusCode, &'static str) {
        match self {
            Self::BadRequest(_) => (StatusCode::BAD_REQUEST, "invalid_body"),
            Self::PayloadTooLarge => (StatusCode::PAYLOAD_TOO_LARGE, "payload_too_large"),
            Self::Validation(_) => (StatusCode::UNPROCESSABLE_ENTITY, "validation_failed"),
            Self::Unauthorized => (StatusCode::UNAUTHORIZED, "unauthorized"),
            Self::Forbidden => (StatusCode::FORBIDDEN, "forbidden"),
            Self::NotFound => (StatusCode::NOT_FOUND, "not_found"),
            Self::Conflict(_) => (StatusCode::CONFLICT, "conflict"),
            Self::RateLimited { .. } => (StatusCode::TOO_MANY_REQUESTS, "rate_limited"),
            Self::Unavailable => (StatusCode::SERVICE_UNAVAILABLE, "unavailable"),
            Self::Internal(_) => (StatusCode::INTERNAL_SERVER_ERROR, "internal"),
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let (status, code) = self.parts();
        if let Self::Internal(e) = &self {
            // `{:#}` prints the whole cause chain for operators; the client sees only "internal error".
            tracing::error!(error = format!("{e:#}"), "request failed");
        }
        let message = match &self {
            Self::BadRequest(detail) => format!("invalid request body: {detail}"),
            other => other.to_string(),
        };
        let fields = if let Self::Validation(f) = &self {
            Some(f.as_slice())
        } else {
            None
        };
        let mut resp = (
            status,
            Json(Body {
                error: Inner {
                    code,
                    message,
                    fields,
                },
            }),
        )
            .into_response();
        match self {
            Self::Unauthorized => {
                resp.headers_mut()
                    .insert(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
            }
            Self::RateLimited { retry_after_secs } => {
                resp.headers_mut()
                    .insert(header::RETRY_AFTER, HeaderValue::from(retry_after_secs));
            }
            _ => {}
        }
        resp
    }
}

impl From<sqlx::Error> for ApiError {
    fn from(e: sqlx::Error) -> Self {
        match e {
            sqlx::Error::PoolTimedOut => Self::Unavailable,
            sqlx::Error::RowNotFound => Self::NotFound,
            other => Self::Internal(other.into()),
        }
    }
}

/// Collects field errors; `finish` turns them into `Err(Validation)` if any.
#[derive(Debug, Default)]
pub struct Validator(Vec<FieldError>);

impl Validator {
    /// Records an error for `field` when `bad` is true.
    pub fn check(&mut self, bad: bool, field: &'static str, message: impl Into<String>) {
        if bad {
            self.0.push(FieldError {
                field,
                message: message.into(),
            });
        }
    }

    /// `Ok(())` or every recorded problem at once.
    ///
    /// # Errors
    /// [`ApiError::Validation`] with all recorded field errors.
    pub fn finish(self) -> Result<(), ApiError> {
        if self.0.is_empty() {
            Ok(())
        } else {
            Err(ApiError::Validation(self.0))
        }
    }
}
