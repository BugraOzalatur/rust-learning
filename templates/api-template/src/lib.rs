//! A small notes REST API: the parts every service needs, in one place.
//!
//! | Route | Behaviour |
//! |---|---|
//! | `GET /health` | `200 ok` |
//! | `POST /notes` | Validate, create → `201` + JSON |
//! | `GET /notes?limit=&offset=` | Paginated list (limit ≤ 100) |
//! | `GET /notes/{id}` | `200` or `404` |
//! | `DELETE /notes/{id}` | `204` or `404` |

mod error;
mod notes;

pub use error::ApiError;
pub use notes::{AppState, NewNote, Note};

use axum::Router;
use axum::http::StatusCode;
use axum::routing::get;
use std::time::Duration;
use tower_http::limit::RequestBodyLimitLayer;
use tower_http::timeout::TimeoutLayer;
use tower_http::trace::TraceLayer;

/// Request bodies above this are rejected with 413 before being read fully.
pub const MAX_BODY_BYTES: usize = 64 * 1024;
/// Requests taking longer than this get 503.
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);

/// Builds the application. Tests call this directly (no network needed).
pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/health", get(|| async { "ok" }))
        .route("/notes", get(notes::list).post(notes::create))
        .route("/notes/{id}", get(notes::get_one).delete(notes::delete))
        .with_state(state)
        // Layers wrap everything above. The last added runs first on the request.
        .layer(RequestBodyLimitLayer::new(MAX_BODY_BYTES))
        .layer(TimeoutLayer::with_status_code(StatusCode::SERVICE_UNAVAILABLE, REQUEST_TIMEOUT))
        .layer(TraceLayer::new_for_http())
}

/// Resolves on Ctrl-C or (Unix) SIGTERM, which is what container orchestrators send.
pub async fn shutdown_signal() {
    let ctrl_c = async {
        if let Err(e) = tokio::signal::ctrl_c().await {
            tracing::error!(error = %e, "cannot listen for Ctrl-C");
            std::future::pending::<()>().await;
        }
    };
    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut s) => {
                s.recv().await;
            }
            Err(e) => {
                tracing::error!(error = %e, "cannot listen for SIGTERM");
                std::future::pending::<()>().await;
            }
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! {
        () = ctrl_c => {},
        () = terminate => {},
    }
    tracing::info!("shutdown signal received; draining in-flight requests");
}
