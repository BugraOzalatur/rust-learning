//! Microservice skeleton. Business routes go in `api()`; the operational parts
//! (health, readiness, request ids, limits, shutdown) are already wired.

pub mod config;

use axum::extract::State;
use axum::http::{HeaderValue, Request, StatusCode};
use axum::routing::get;
use axum::{Json, Router};
use serde::Serialize;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;
use tower_http::limit::RequestBodyLimitLayer;
use tower_http::request_id::{
    MakeRequestId, PropagateRequestIdLayer, RequestId, SetRequestIdLayer,
};
use tower_http::timeout::TimeoutLayer;
use tower_http::trace::TraceLayer;

/// Shared state.
#[derive(Debug, Clone)]
pub struct AppState {
    /// Name reported by `/health`.
    pub service_name: Arc<str>,
    /// Cleared when shutdown starts, so load balancers stop routing new traffic here.
    pub ready: Arc<AtomicBool>,
}

impl AppState {
    /// New state, initially ready.
    #[must_use]
    pub fn new(service_name: &str) -> Self {
        Self {
            service_name: service_name.into(),
            ready: Arc::new(AtomicBool::new(true)),
        }
    }
}

/// Request ids: `<process-start-nanos>-<counter>`. Unique within and across restarts in
/// practice, no extra dependency. An incoming `x-request-id` header is kept as is.
#[derive(Debug, Clone)]
struct Counter {
    prefix: Arc<str>,
    next: Arc<AtomicU64>,
}

impl MakeRequestId for Counter {
    fn make_request_id<B>(&mut self, _req: &Request<B>) -> Option<RequestId> {
        let n = self.next.fetch_add(1, Ordering::Relaxed);
        HeaderValue::from_str(&format!("{}-{n}", self.prefix))
            .ok()
            .map(RequestId::new)
    }
}

#[derive(Serialize)]
struct Health {
    status: &'static str,
    service: String,
    version: &'static str,
}

/// Liveness: the process is running and can serve HTTP. Never checks dependencies,
/// or a database outage would make the orchestrator restart every replica.
async fn health(State(s): State<AppState>) -> Json<Health> {
    Json(Health {
        status: "ok",
        service: s.service_name.to_string(),
        version: env!("CARGO_PKG_VERSION"),
    })
}

/// Readiness: should this instance receive traffic? Check critical dependencies here
/// (e.g. a cheap `SELECT 1` with a short timeout) in a real service.
async fn ready(State(s): State<AppState>) -> StatusCode {
    if s.ready.load(Ordering::Acquire) {
        StatusCode::OK
    } else {
        StatusCode::SERVICE_UNAVAILABLE
    }
}

/// Business routes. Replace with your own.
fn api() -> Router<AppState> {
    Router::new().route(
        "/api/v1/echo/{word}",
        get(|axum::extract::Path(w): axum::extract::Path<String>| async move { w }),
    )
}

/// Builds the full router with operational endpoints and middleware.
pub fn router(state: AppState, request_timeout: Duration) -> Router {
    let ids = Counter {
        prefix: format!(
            "{:x}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        )
        .into(),
        next: Arc::new(AtomicU64::new(1)),
    };
    Router::new()
        .route("/health", get(health))
        .route("/ready", get(ready))
        .merge(api())
        .with_state(state)
        .layer(RequestBodyLimitLayer::new(1024 * 1024))
        .layer(TimeoutLayer::with_status_code(StatusCode::SERVICE_UNAVAILABLE, request_timeout))
        .layer(TraceLayer::new_for_http())
        // Outermost: assign the id first, and copy it onto the response last.
        .layer(PropagateRequestIdLayer::x_request_id())
        .layer(SetRequestIdLayer::x_request_id(ids))
}
