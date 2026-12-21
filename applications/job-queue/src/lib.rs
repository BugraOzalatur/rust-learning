//! Production application B: a distributed job system on PostgreSQL.
//!
//! - [`store`]: all SQL (claim with `FOR UPDATE SKIP LOCKED`, leases, fenced writes, reaper).
//! - [`worker`]: claim loop with bounded concurrency, heartbeats, retries, graceful shutdown.
//! - [`api`]: HTTP API for submission, status, cancellation, dead-letter retry, metrics.
//!
//! Delivery is **at least once**; handlers must be idempotent. See `ARCHITECTURE.md`.

pub mod api;
pub mod handlers;
pub mod job;
pub mod metrics;
pub mod retry;
pub mod store;
pub mod worker;

/// Embedded migrations (`migrations/`).
pub static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");

/// Resolves on SIGTERM or Ctrl-C.
pub async fn shutdown_signal() {
    let ctrl_c = async {
        if tokio::signal::ctrl_c().await.is_err() {
            std::future::pending::<()>().await;
        }
    };
    #[cfg(unix)]
    let term = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut s) => {
                s.recv().await;
            }
            Err(_) => std::future::pending::<()>().await,
        }
    };
    #[cfg(not(unix))]
    let term = std::future::pending::<()>();
    tokio::select! {
        () = ctrl_c => {}
        () = term => {}
    }
}
