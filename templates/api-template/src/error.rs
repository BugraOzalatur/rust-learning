//! One error type for all handlers, mapped to HTTP responses in one place.

use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde_json::json;

/// Everything a handler can fail with.
#[derive(Debug, thiserror::Error)]
pub enum ApiError {
    /// Input failed validation (field → message).
    #[error("validation failed")]
    Validation(Vec<(&'static str, String)>),
    /// The request body was rejected by an extractor (malformed JSON, wrong content type,
    /// too large). axum's rejection status and message are safe to show.
    #[error("rejected ({status}): {message}")]
    Rejected {
        /// 400, 413, 415 or 422, as decided by axum.
        status: StatusCode,
        /// Human-readable reason.
        message: String,
    },
    /// No such resource.
    #[error("not found")]
    NotFound,
    /// A bug or infrastructure failure. The detail is logged, never sent to the client.
    #[error("internal error: {0}")]
    Internal(String),
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let (status, body) = match &self {
            Self::Validation(fields) => (
                StatusCode::UNPROCESSABLE_ENTITY,
                json!({ "error": "validation_failed", "fields": fields.iter().map(|(f, m)| json!({"field": f, "message": m})).collect::<Vec<_>>() }),
            ),
            Self::Rejected { status, message } => (
                *status,
                json!({ "error": "bad_request", "message": message }),
            ),
            Self::NotFound => (StatusCode::NOT_FOUND, json!({ "error": "not_found" })),
            Self::Internal(detail) => {
                tracing::error!(%detail, "internal error");
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    json!({ "error": "internal" }),
                )
            }
        };
        (status, Json(body)).into_response()
    }
}

impl From<axum::extract::rejection::JsonRejection> for ApiError {
    fn from(r: axum::extract::rejection::JsonRejection) -> Self {
        // Keep axum's status: e.g. 413 when the body limit layer cut the body off.
        Self::Rejected {
            status: r.status(),
            message: r.body_text(),
        }
    }
}
