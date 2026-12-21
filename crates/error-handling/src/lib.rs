//! Reusable building blocks for application error handling.
//!
//! This crate is the executable companion of
//! [`docs/06-error-handling`](../../../docs/06-error-handling/README.md).
//! It deliberately has a small surface:
//!
//! * [`ErrorKind`]: a closed classification that drives HTTP status codes,
//!   CLI exit codes and retry decisions in a single place.
//! * [`AppError`]: an application-boundary error that keeps a **public**
//!   message, which is safe to show to users, apart from an **internal**
//!   source chain, which goes to logs.
//! * [`ResultExt`]: attaches a kind and a public message to any error.
//! * [`chain`] and [`display_chain`]: walk [`std::error::Error::source`].
//! * [`Redacted`]: a wrapper that keeps secrets out of `Debug` and `Display`.
//!
//! Libraries should usually expose their own `thiserror` enums instead of
//! this type. `AppError` belongs at the edge of an application, where
//! failures are turned into responses (see `docs/06-error-handling`,
//! "Libraries vs applications").
//!
//! ```
//! use error_handling::{AppError, ErrorKind, ResultExt};
//!
//! fn load_user(id: u64) -> Result<String, AppError> {
//!     let raw: Result<String, std::io::Error> =
//!         Err(std::io::Error::new(std::io::ErrorKind::NotFound, "users/42.json missing"));
//!     raw.with_kind(ErrorKind::NotFound, format!("user {id} does not exist"))
//! }
//!
//! let err = load_user(42).unwrap_err();
//! assert_eq!(err.http_status(), 404);
//! assert_eq!(err.public_message(), "user 42 does not exist");
//! // The file path stays in the internal chain, for logs only.
//! assert!(error_handling::display_chain(&err).contains("users/42.json"));
//! ```

mod chain;
mod redacted;

pub use chain::{chain, display_chain};
pub use redacted::Redacted;

use std::error::Error as StdError;
use std::fmt;

/// Boxed, thread-safe source error. `Send + Sync + 'static` so it can cross
/// threads and async task boundaries.
pub type BoxError = Box<dyn StdError + Send + Sync + 'static>;

/// Closed classification of failures at an application boundary.
///
/// Adding a variant is a breaking change on purpose: every `match` on the
/// kind (status mapping, exit codes, retries) must decide how to handle it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ErrorKind {
    /// Input failed validation. The caller must change the request.
    Validation,
    /// The resource does not exist.
    NotFound,
    /// The request conflicts with current state, e.g. a duplicate key.
    Conflict,
    /// The caller is not authenticated.
    Unauthorized,
    /// The caller is authenticated but not allowed to do this.
    Forbidden,
    /// The caller exceeded a rate limit.
    RateLimited,
    /// An operation did not finish in time.
    Timeout,
    /// A dependency (database, upstream service) is temporarily unavailable.
    Unavailable,
    /// A bug or an unexpected failure. Details are never shown to users.
    Internal,
}

impl ErrorKind {
    /// HTTP status code for this kind (RFC 9110 semantics).
    #[must_use]
    pub const fn http_status(self) -> u16 {
        match self {
            Self::Validation => 400,
            Self::Unauthorized => 401,
            Self::Forbidden => 403,
            Self::NotFound => 404,
            Self::Conflict => 409,
            Self::RateLimited => 429,
            Self::Internal => 500,
            Self::Unavailable => 503,
            Self::Timeout => 504,
        }
    }

    /// Process exit code for CLI applications, following the BSD `sysexits.h`
    /// convention where one applies.
    #[must_use]
    pub const fn exit_code(self) -> u8 {
        match self {
            Self::Validation => 65,                                      // EX_DATAERR
            Self::NotFound => 66,                                        // EX_NOINPUT
            Self::Unauthorized | Self::Forbidden => 77,                  // EX_NOPERM
            Self::Unavailable | Self::Timeout | Self::RateLimited => 75, // EX_TEMPFAIL
            Self::Conflict => 73,                                        // EX_CANTCREAT
            Self::Internal => 70,                                        // EX_SOFTWARE
        }
    }

    /// Whether retrying the *same* request may succeed later.
    ///
    /// This is a hint. A retry is safe only if the operation is idempotent
    /// (see `docs/30-production-engineering`).
    #[must_use]
    pub const fn is_retryable(self) -> bool {
        matches!(self, Self::Timeout | Self::Unavailable | Self::RateLimited)
    }

    /// Generic, user-safe message used when none was supplied.
    #[must_use]
    pub const fn default_message(self) -> &'static str {
        match self {
            Self::Validation => "the request is invalid",
            Self::NotFound => "the requested resource was not found",
            Self::Conflict => "the request conflicts with the current state",
            Self::Unauthorized => "authentication is required",
            Self::Forbidden => "you are not allowed to perform this action",
            Self::RateLimited => "too many requests; retry later",
            Self::Timeout => "the operation timed out",
            Self::Unavailable => "the service is temporarily unavailable",
            Self::Internal => "an internal error occurred",
        }
    }
}

impl fmt::Display for ErrorKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.default_message())
    }
}

/// Application-boundary error: a kind, a public message and an optional
/// internal source.
///
/// `Display` prints only the public message. The internal cause is reached
/// through [`StdError::source`], so a logger that walks the chain (for
/// example [`display_chain`]) records it and a response body built from
/// `Display` does not.
#[derive(Debug, thiserror::Error)]
#[error("{message}")]
pub struct AppError {
    kind: ErrorKind,
    message: String,
    #[source]
    source: Option<BoxError>,
}

impl AppError {
    /// Creates an error with an explicit public message.
    pub fn new(kind: ErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
            source: None,
        }
    }

    /// Creates an error using [`ErrorKind::default_message`].
    #[must_use]
    pub fn from_kind(kind: ErrorKind) -> Self {
        Self::new(kind, kind.default_message())
    }

    /// Wraps an internal failure. The public message is always the generic
    /// [`ErrorKind::Internal`] text, so internal details cannot leak.
    pub fn internal(source: impl Into<BoxError>) -> Self {
        Self::from_kind(ErrorKind::Internal).with_source(source)
    }

    /// Attaches (or replaces) the internal source error.
    #[must_use]
    pub fn with_source(mut self, source: impl Into<BoxError>) -> Self {
        self.source = Some(source.into());
        self
    }

    /// The classification.
    #[must_use]
    pub const fn kind(&self) -> ErrorKind {
        self.kind
    }

    // ANCHOR: public_message
    /// The message that is safe to return to a client.
    ///
    /// For [`ErrorKind::Internal`] this is always the generic message, even
    /// if someone built the error with [`AppError::new`] and a detailed text.
    /// That is the defence-in-depth rule from `docs/19-security`.
    #[must_use]
    pub fn public_message(&self) -> &str {
        match self.kind {
            ErrorKind::Internal => ErrorKind::Internal.default_message(),
            _ => &self.message,
        }
    }
    // ANCHOR_END: public_message

    /// Shortcut for `self.kind().http_status()`.
    #[must_use]
    pub const fn http_status(&self) -> u16 {
        self.kind.http_status()
    }

    /// Shortcut for `self.kind().is_retryable()`.
    #[must_use]
    pub const fn is_retryable(&self) -> bool {
        self.kind.is_retryable()
    }
}

/// Converts any `Result` into a `Result<T, AppError>` with a kind and a
/// public message. The original error becomes the internal source.
pub trait ResultExt<T> {
    /// Classifies the error and attaches a user-safe message.
    ///
    /// # Errors
    /// Returns an [`AppError`] if `self` is `Err`.
    fn with_kind(self, kind: ErrorKind, message: impl Into<String>) -> Result<T, AppError>;

    /// Classifies the error as [`ErrorKind::Internal`].
    ///
    /// # Errors
    /// Returns an [`AppError`] if `self` is `Err`.
    fn internal(self) -> Result<T, AppError>;
}

impl<T, E> ResultExt<T> for Result<T, E>
where
    E: Into<BoxError>,
{
    fn with_kind(self, kind: ErrorKind, message: impl Into<String>) -> Result<T, AppError> {
        // `map_err` takes a closure, so `message` is converted only on the error path.
        self.map_err(|e| AppError::new(kind, message).with_source(e))
    }

    fn internal(self) -> Result<T, AppError> {
        self.map_err(AppError::internal)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io;

    #[test]
    fn status_codes_cover_every_kind() {
        let kinds = [
            (ErrorKind::Validation, 400),
            (ErrorKind::Unauthorized, 401),
            (ErrorKind::Forbidden, 403),
            (ErrorKind::NotFound, 404),
            (ErrorKind::Conflict, 409),
            (ErrorKind::RateLimited, 429),
            (ErrorKind::Internal, 500),
            (ErrorKind::Unavailable, 503),
            (ErrorKind::Timeout, 504),
        ];
        for (kind, status) in kinds {
            assert_eq!(kind.http_status(), status, "{kind:?}");
        }
    }

    #[test]
    fn internal_errors_never_expose_details() {
        let err = AppError::new(
            ErrorKind::Internal,
            "SELECT * FROM users failed: password=hunter2",
        );
        assert_eq!(err.public_message(), "an internal error occurred");
    }

    #[test]
    fn display_shows_only_public_message_and_source_is_preserved() {
        let io = io::Error::new(io::ErrorKind::ConnectionRefused, "db:5432 refused");
        let err: AppError = Err::<(), _>(io)
            .with_kind(ErrorKind::Unavailable, "database unavailable")
            .unwrap_err();

        assert_eq!(err.to_string(), "database unavailable");
        assert!(err.is_retryable());
        let source = StdError::source(&err).expect("source kept");
        assert!(source.to_string().contains("db:5432"));
    }

    #[test]
    fn only_transient_kinds_are_retryable() {
        assert!(ErrorKind::Timeout.is_retryable());
        assert!(!ErrorKind::Validation.is_retryable());
        assert!(!ErrorKind::Internal.is_retryable());
    }

    #[test]
    fn app_error_is_send_sync_static() {
        fn assert_bounds<T: Send + Sync + 'static>() {}
        assert_bounds::<AppError>();
    }
}
