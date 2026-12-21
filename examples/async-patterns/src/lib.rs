//! Production-oriented async patterns on Tokio, each with deterministic tests.
//!
//! | Module | Pattern |
//! |---|---|
//! | [`bounded`] | Run many async jobs with a concurrency limit; collect results and errors |
//! | [`retry`] | Retry with exponential backoff, full jitter and an attempt budget |
//! | [`rate_limit`] | Token-bucket rate limiter (no lock held across `.await`) |
//! | [`cancellation`] | Cancellation safety: what `select!` and timeouts drop, and how to stay correct |
//! | [`shutdown`] | Worker service with graceful shutdown, a grace period and forced abort |
//! | [`actor`] | Actor with a bounded mailbox and request/response via oneshot |
//! | [`http`] | Minimal HTTP/1.1 GET client with timeouts and size limits; concurrent fetching |
//!
//! Time-based tests use Tokio's paused clock (`start_paused = true`), so they
//! are deterministic and run instantly.

pub mod actor;
pub mod bounded;
pub mod cancellation;
pub mod http;
pub mod rate_limit;
pub mod retry;
pub mod shutdown;
