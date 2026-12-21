//! Typed client for the notes API defined by `templates/api-template`.
//!
//! Reliability rules applied (AGENTS.md rule 21):
//! - every request has a connect timeout and a total timeout;
//! - **only idempotent requests are retried** (`GET`, `DELETE`); `POST /notes` is never retried
//!   automatically, because a timeout doesn't tell us whether the note was created;
//! - retries happen on connection errors, timeouts, 5xx, 429, with exponential backoff, jitter,
//!   an attempt budget, and the server's `Retry-After` when present (capped);
//! - HTTP errors become typed variants; the server's validation details are preserved.

use reqwest::{Method, StatusCode, header};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::time::Duration;
use thiserror::Error;

/// A note.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Note {
    /// Id.
    pub id: u64,
    /// Title.
    pub title: String,
    /// Body.
    pub body: String,
}

/// Payload to create a note.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NewNote<'a> {
    /// Title.
    pub title: &'a str,
    /// Body.
    pub body: &'a str,
}

/// One invalid field.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct FieldError {
    /// Field name.
    pub field: String,
    /// Message.
    pub message: String,
}

/// Client errors.
#[derive(Debug, Error)]
pub enum ApiError {
    /// 404.
    #[error("not found")]
    NotFound,
    /// 422 with field details.
    #[error("validation failed: {}", .0.iter().map(|f| format!("{}: {}", f.field, f.message)).collect::<Vec<_>>().join(", "))]
    Validation(Vec<FieldError>),
    /// Other 4xx (the request itself is wrong; retrying won't help).
    #[error("request rejected ({status}): {message}")]
    Rejected {
        /// Status.
        status: StatusCode,
        /// Server message, if any.
        message: String,
    },
    /// Still failing after all attempts (5xx, 429, timeouts, connection errors).
    #[error("gave up after {attempts} attempt(s): {last}")]
    Unavailable {
        /// Attempts made.
        attempts: u32,
        /// Last failure.
        last: String,
    },
    /// Response body didn't match the expected type.
    #[error("unexpected response body: {0}")]
    Decode(String),
    /// Invalid base URL or client setup.
    #[error("configuration: {0}")]
    Config(String),
}

/// Retry settings.
#[derive(Debug, Clone, Copy)]
pub struct Retry {
    /// Total attempts for idempotent requests.
    pub max_attempts: u32,
    /// First backoff.
    pub base: Duration,
    /// Cap for backoff and for honoured `Retry-After`.
    pub max: Duration,
}

impl Default for Retry {
    fn default() -> Self {
        Self {
            max_attempts: 4,
            base: Duration::from_millis(200),
            max: Duration::from_secs(10),
        }
    }
}

/// The client. Holds a connection pool: create once, clone cheaply.
#[derive(Debug, Clone)]
pub struct Client {
    http: reqwest::Client,
    base: reqwest::Url,
    retry: Retry,
}

#[derive(Debug, Deserialize)]
struct ErrorBody {
    #[serde(default)]
    message: Option<String>,
    #[serde(default)]
    fields: Vec<FieldError>,
}

enum Outcome {
    Done(reqwest::Response),
    Retry {
        why: String,
        after: Option<Duration>,
    },
    Fail(ApiError),
}

fn retry_after(resp: &reqwest::Response) -> Option<Duration> {
    // Only the delta-seconds form; the HTTP-date form is rare for APIs and ignored here.
    resp.headers()
        .get(header::RETRY_AFTER)?
        .to_str()
        .ok()?
        .trim()
        .parse()
        .ok()
        .map(Duration::from_secs)
}

/// Full jitter from the system clock's sub-second nanos: good enough to de-synchronize clients,
/// not a source of randomness for anything else.
fn jitter() -> f64 {
    let n = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.subsec_nanos());
    f64::from(n % 1_000_000) / 1_000_000.0
}

impl Client {
    /// Builds a client for `base_url` (e.g. `http://127.0.0.1:3000`).
    ///
    /// # Errors
    /// [`ApiError::Config`] for an invalid URL or TLS setup failure.
    pub fn new(base_url: &str, timeout: Duration, retry: Retry) -> Result<Self, ApiError> {
        let base = reqwest::Url::parse(base_url)
            .map_err(|e| ApiError::Config(format!("base URL: {e}")))?;
        if !matches!(base.scheme(), "http" | "https") || base.cannot_be_a_base() {
            return Err(ApiError::Config(
                "base URL must be http(s)://host[:port][/path]".into(),
            ));
        }
        let http = reqwest::Client::builder()
            .user_agent(concat!("notes-client/", env!("CARGO_PKG_VERSION")))
            .connect_timeout(timeout.min(Duration::from_secs(5)))
            .timeout(timeout)
            .redirect(reqwest::redirect::Policy::limited(3))
            .build()
            .map_err(|e| ApiError::Config(e.to_string()))?;
        Ok(Self { http, base, retry })
    }

    fn url(&self, path: &str) -> Result<reqwest::Url, ApiError> {
        self.base
            .join(path)
            .map_err(|e| ApiError::Config(e.to_string()))
    }

    async fn attempt(&self, method: Method, path: &str, body: Option<&NewNote<'_>>) -> Outcome {
        let url = match self.url(path) {
            Ok(u) => u,
            Err(e) => return Outcome::Fail(e),
        };
        let mut req = self.http.request(method, url);
        if let Some(b) = body {
            req = req.json(b);
        }
        let resp = match req.send().await {
            Ok(r) => r,
            Err(e) if e.is_timeout() => {
                return Outcome::Retry {
                    why: "timed out".into(),
                    after: None,
                };
            }
            Err(e) if e.is_connect() || e.is_request() => {
                return Outcome::Retry {
                    why: format!("connection failed: {e}"),
                    after: None,
                };
            }
            Err(e) => {
                return Outcome::Fail(ApiError::Unavailable {
                    attempts: 1,
                    last: e.to_string(),
                });
            }
        };
        let status = resp.status();
        if status.is_success() {
            return Outcome::Done(resp);
        }
        if status == StatusCode::TOO_MANY_REQUESTS || status.is_server_error() {
            return Outcome::Retry {
                why: format!("HTTP {status}"),
                after: retry_after(&resp),
            };
        }
        // Other 4xx: read the structured error body (bounded by the client timeout).
        let err: ErrorBody = resp.json().await.unwrap_or(ErrorBody {
            message: None,
            fields: Vec::new(),
        });
        Outcome::Fail(match status {
            StatusCode::NOT_FOUND => ApiError::NotFound,
            StatusCode::UNPROCESSABLE_ENTITY if !err.fields.is_empty() => {
                ApiError::Validation(err.fields)
            }
            _ => ApiError::Rejected {
                status,
                message: err.message.unwrap_or_default(),
            },
        })
    }

    async fn call(
        &self,
        method: Method,
        path: &str,
        body: Option<&NewNote<'_>>,
    ) -> Result<reqwest::Response, ApiError> {
        let idempotent = matches!(
            method,
            Method::GET | Method::HEAD | Method::PUT | Method::DELETE
        );
        let attempts = if idempotent {
            self.retry.max_attempts.max(1)
        } else {
            1
        };
        let mut last = String::new();
        for n in 1..=attempts {
            match self.attempt(method.clone(), path, body).await {
                Outcome::Done(r) => return Ok(r),
                Outcome::Fail(e) => return Err(e),
                Outcome::Retry { why, after } => {
                    last = why;
                    if n < attempts {
                        let backoff = self
                            .retry
                            .base
                            .saturating_mul(1 << (n - 1).min(16))
                            .min(self.retry.max)
                            .mul_f64(jitter());
                        // Honour Retry-After, but never wait longer than our own cap.
                        tokio::time::sleep(after.map_or(backoff, |a| a.min(self.retry.max))).await;
                    }
                }
            }
        }
        Err(ApiError::Unavailable { attempts, last })
    }

    async fn decode<T: DeserializeOwned>(resp: reqwest::Response) -> Result<T, ApiError> {
        resp.json()
            .await
            .map_err(|e| ApiError::Decode(e.to_string()))
    }

    /// `GET /notes`.
    ///
    /// # Errors
    /// See [`ApiError`].
    pub async fn list(&self) -> Result<Vec<Note>, ApiError> {
        Self::decode(self.call(Method::GET, "notes", None).await?).await
    }

    /// `GET /notes/{id}`.
    ///
    /// # Errors
    /// [`ApiError::NotFound`] and others.
    pub async fn get(&self, id: u64) -> Result<Note, ApiError> {
        Self::decode(self.call(Method::GET, &format!("notes/{id}"), None).await?).await
    }

    /// `POST /notes`. Not retried (not idempotent).
    ///
    /// # Errors
    /// [`ApiError::Validation`] and others.
    pub async fn create(&self, note: &NewNote<'_>) -> Result<Note, ApiError> {
        Self::decode(self.call(Method::POST, "notes", Some(note)).await?).await
    }

    /// `DELETE /notes/{id}`.
    ///
    /// # Errors
    /// [`ApiError::NotFound`] and others.
    pub async fn delete(&self, id: u64) -> Result<(), ApiError> {
        self.call(Method::DELETE, &format!("notes/{id}"), None)
            .await
            .map(|_| ())
    }
}
