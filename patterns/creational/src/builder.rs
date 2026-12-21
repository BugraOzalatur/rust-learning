//! # Builder
//!
//! **Problem.** A type has several optional settings with sensible defaults
//! and a few required ones. A constructor with eight parameters is
//! unreadable, and `Option` parameters (`new(url, None, None, Some(3))`)
//! hide intent.
//!
//! **Solution.** A separate builder collects settings by value
//! (`fn timeout(mut self, ..) -> Self`) and validates everything once in
//! `build()`. Validation errors are returned, never panicked.
//!
//! ```
//! use std::time::Duration;
//! use patterns_creational::builder::HttpClientConfig;
//!
//! let cfg = HttpClientConfig::builder("https://api.example.com")
//!     .timeout(Duration::from_secs(5))
//!     .max_retries(2)
//!     .header("accept", "application/json")
//!     .build()?;
//! assert_eq!(cfg.max_retries(), 2);
//! # Ok::<(), patterns_creational::builder::BuildError>(())
//! ```
//!
//! **Benefits.** Readable call sites; defaults live in one place; the built
//! type can be immutable and always valid.
//!
//! **Drawbacks.** More code. With *required* fields, either take them in
//! `builder(..)` as done here, or use the type-state pattern (see
//! `patterns-rust-specific::typestate`) so that a missing field is a
//! *compile* error.
//!
//! **Alternatives.** A plain struct with public fields plus
//! `..Default::default()` is often enough when no validation is needed.
//! Derive crates such as `bon` or `derive_builder` remove the boilerplate but
//! add a dependency.
//!
//! **Performance.** Builders are moved by value; for small structs the moves
//! are usually optimized away. Building happens once, so it is not a hot path.

use std::time::Duration;

/// Validated, immutable HTTP client configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpClientConfig {
    base_url: String,
    timeout: Duration,
    max_retries: u32,
    headers: Vec<(String, String)>,
}

/// Why `build()` failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BuildError {
    /// The base URL is not `http://` or `https://`.
    InvalidScheme,
    /// The timeout is zero or longer than five minutes.
    InvalidTimeout(Duration),
    /// More than 10 retries were requested.
    TooManyRetries(u32),
    /// A header name was empty or contained characters other than ASCII letters, digits and `-`.
    InvalidHeaderName(String),
}

impl std::fmt::Display for BuildError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidScheme => f.write_str("base URL must start with http:// or https://"),
            Self::InvalidTimeout(d) => write!(f, "timeout {d:?} must be in (0, 300s]"),
            Self::TooManyRetries(n) => write!(f, "max_retries {n} exceeds 10"),
            Self::InvalidHeaderName(h) => write!(f, "invalid header name {h:?}"),
        }
    }
}
impl std::error::Error for BuildError {}

impl HttpClientConfig {
    /// Starts a builder. The required field is a parameter here, not a setter.
    pub fn builder(base_url: impl Into<String>) -> HttpClientConfigBuilder {
        HttpClientConfigBuilder {
            base_url: base_url.into(),
            timeout: Duration::from_secs(30),
            max_retries: 3,
            headers: Vec::new(),
        }
    }

    /// Base URL.
    #[must_use]
    pub fn base_url(&self) -> &str {
        &self.base_url
    }
    /// Per-request timeout.
    #[must_use]
    pub const fn timeout(&self) -> Duration {
        self.timeout
    }
    /// Retry budget.
    #[must_use]
    pub const fn max_retries(&self) -> u32 {
        self.max_retries
    }
    /// Default headers.
    #[must_use]
    pub fn headers(&self) -> &[(String, String)] {
        &self.headers
    }
}

/// Builder for [`HttpClientConfig`].
#[derive(Debug, Clone)]
#[must_use = "a builder does nothing until `.build()` is called"]
pub struct HttpClientConfigBuilder {
    base_url: String,
    timeout: Duration,
    max_retries: u32,
    headers: Vec<(String, String)>,
}

impl HttpClientConfigBuilder {
    /// Sets the per-request timeout (default 30 s).
    pub const fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    /// Sets the retry budget (default 3).
    pub const fn max_retries(mut self, n: u32) -> Self {
        self.max_retries = n;
        self
    }

    /// Adds a default header.
    pub fn header(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.headers.push((name.into(), value.into()));
        self
    }

    /// Validates every setting and produces the immutable config.
    ///
    /// # Errors
    /// Returns the first [`BuildError`] found.
    pub fn build(self) -> Result<HttpClientConfig, BuildError> {
        if !(self.base_url.starts_with("https://") || self.base_url.starts_with("http://")) {
            return Err(BuildError::InvalidScheme);
        }
        if self.timeout.is_zero() || self.timeout > Duration::from_secs(300) {
            return Err(BuildError::InvalidTimeout(self.timeout));
        }
        if self.max_retries > 10 {
            return Err(BuildError::TooManyRetries(self.max_retries));
        }
        if let Some((bad, _)) = self.headers.iter().find(|(n, _)| {
            n.is_empty() || !n.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        }) {
            return Err(BuildError::InvalidHeaderName(bad.clone()));
        }
        Ok(HttpClientConfig {
            base_url: self.base_url,
            timeout: self.timeout,
            max_retries: self.max_retries,
            headers: self.headers,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_apply() {
        let c = HttpClientConfig::builder("http://localhost")
            .build()
            .unwrap();
        assert_eq!(c.timeout(), Duration::from_secs(30));
        assert_eq!(c.max_retries(), 3);
        assert!(c.headers().is_empty());
        assert_eq!(c.base_url(), "http://localhost");
    }

    #[test]
    fn validation_errors() {
        let b = || HttpClientConfig::builder("https://x");
        assert_eq!(
            HttpClientConfig::builder("ftp://x").build(),
            Err(BuildError::InvalidScheme)
        );
        assert_eq!(
            b().timeout(Duration::ZERO).build(),
            Err(BuildError::InvalidTimeout(Duration::ZERO))
        );
        assert_eq!(
            b().max_retries(11).build(),
            Err(BuildError::TooManyRetries(11))
        );
        assert_eq!(
            b().header("bad name", "v").build(),
            Err(BuildError::InvalidHeaderName("bad name".into()))
        );
    }
}
