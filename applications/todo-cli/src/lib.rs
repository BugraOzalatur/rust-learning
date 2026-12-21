//! Library half of the `todo` CLI. `main.rs` only parses arguments and maps
//! errors to exit codes, so all behaviour is unit-testable without spawning
//! processes.

pub mod model;
pub mod store;

use error_handling::ErrorKind;

/// Every failure the application can report.
#[derive(Debug, thiserror::Error)]
pub enum TodoError {
    /// No task with this id.
    #[error("no task with id {0}")]
    NotFound(u32),
    /// Rejected input.
    #[error("invalid input: {0}")]
    Invalid(&'static str),
    /// The store file could not be read or written.
    #[error("cannot access {path}")]
    Io {
        /// File involved.
        path: std::path::PathBuf,
        /// Underlying I/O error.
        #[source]
        source: std::io::Error,
    },
    /// The store file exists but is not valid JSON for this schema.
    #[error("{path} is corrupted")]
    Corrupt {
        /// File involved.
        path: std::path::PathBuf,
        /// Parse error with line and column.
        #[source]
        source: serde_json::Error,
    },
}

impl TodoError {
    /// Classification shared with the other reference applications.
    #[must_use]
    pub const fn kind(&self) -> ErrorKind {
        match self {
            Self::NotFound(_) => ErrorKind::NotFound,
            Self::Invalid(_) | Self::Corrupt { .. } => ErrorKind::Validation,
            Self::Io { .. } => ErrorKind::Unavailable,
        }
    }
}
