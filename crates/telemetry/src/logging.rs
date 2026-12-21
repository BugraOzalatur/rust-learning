//! Structured logging setup.

use std::str::FromStr;
use tracing_subscriber::EnvFilter;
use tracing_subscriber::fmt::MakeWriter;

/// Output format of log lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogFormat {
    /// One JSON object per line: for log collectors.
    Json,
    /// Human-readable, for terminals.
    Pretty,
}

impl FromStr for LogFormat {
    type Err = Error;
    fn from_str(s: &str) -> Result<Self, Error> {
        match s {
            "json" => Ok(Self::Json),
            "pretty" => Ok(Self::Pretty),
            other => Err(Error::Format(other.to_owned())),
        }
    }
}

/// Logging setup errors.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Unknown [`LogFormat`] name.
    #[error("unknown log format {0:?} (expected \"json\" or \"pretty\")")]
    Format(String),
    /// Invalid filter directive.
    #[error("invalid log filter: {0}")]
    Filter(String),
    /// A global subscriber was already installed.
    #[error("a global tracing subscriber is already set")]
    AlreadySet,
}

// ANCHOR: subscriber
/// Builds a subscriber writing to `writer`. `filter` uses `RUST_LOG` syntax (`info,sqlx=warn`).
///
/// The two formats produce different subscriber types, hence the box. Tests pass an in-memory
/// writer and install the subscriber only for their scope with
/// [`tracing::subscriber::with_default`].
///
/// # Errors
/// [`Error::Filter`] for an invalid directive.
pub fn subscriber<W>(
    format: LogFormat,
    filter: &str,
    writer: W,
) -> Result<Box<dyn tracing::Subscriber + Send + Sync>, Error>
where
    W: for<'w> MakeWriter<'w> + Send + Sync + 'static,
{
    let filter = EnvFilter::try_new(filter).map_err(|e| Error::Filter(e.to_string()))?;
    let builder = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(writer);
    Ok(match format {
        // Fields at the top level of each object; the current span's fields are included, so a
        // `request_id` recorded on the request span appears on every line logged inside it.
        LogFormat::Json => Box::new(
            builder
                .json()
                .flatten_event(true)
                .with_current_span(true)
                .with_span_list(false)
                .finish(),
        ),
        LogFormat::Pretty => Box::new(builder.compact().finish()),
    })
}

/// Installs the process-wide subscriber, writing to stdout. `RUST_LOG`, when set, overrides
/// `default_filter`.
///
/// # Errors
/// Invalid filter, or a subscriber is already installed.
pub fn init(format: LogFormat, default_filter: &str) -> Result<(), Error> {
    let filter = std::env::var("RUST_LOG").unwrap_or_else(|_| default_filter.to_owned());
    let sub = subscriber(format, &filter, std::io::stdout)?;
    tracing::subscriber::set_global_default(sub).map_err(|_| Error::AlreadySet)
}
// ANCHOR_END: subscriber
