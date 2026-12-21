//! Production application A: a task-management REST API.
//!
//! Layers, outermost first: request id → tracing span → response request id → timeout →
//! body limit → per-IP rate limit (`/v1/*`) → stricter auth rate limit (login, register) → handler.
//! See `ARCHITECTURE.md`.

pub mod auth;
pub mod config;
pub mod error;
pub mod rate_limit;
mod routes;

use auth::Passwords;
use axum::Router;
use axum::extract::{ConnectInfo, DefaultBodyLimit, Request, State};
use axum::http::{HeaderName, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use config::Config;
use error::ApiError;
use rate_limit::RateLimiter;
use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tower_http::request_id::{MakeRequestUuid, PropagateRequestIdLayer, SetRequestIdLayer};
use tower_http::timeout::TimeoutLayer;
use tower_http::trace::{DefaultOnResponse, TraceLayer};

/// Embedded migrations (`migrations/`), applied by `migrate` or at startup.
pub static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");

/// The OpenAPI 3.1 description served at `/openapi.json`.
pub const OPENAPI: &str = include_str!("../openapi.json");

/// Every route, as `(method, path)`. A test checks this list against `openapi.json`.
pub const ROUTES: &[(&str, &str)] = &[
    ("GET", "/health/live"),
    ("GET", "/health/ready"),
    ("GET", "/openapi.json"),
    ("POST", "/v1/auth/register"),
    ("POST", "/v1/auth/login"),
    ("POST", "/v1/auth/logout"),
    ("GET", "/v1/me"),
    ("GET", "/v1/tasks"),
    ("POST", "/v1/tasks"),
    ("GET", "/v1/tasks/{id}"),
    ("PATCH", "/v1/tasks/{id}"),
    ("DELETE", "/v1/tasks/{id}"),
    ("GET", "/v1/admin/users"),
];

/// Shared, cheaply clonable state.
#[derive(Debug, Clone)]
pub struct AppState {
    /// Connection pool.
    pub pool: PgPool,
    /// Password hashing.
    pub passwords: Passwords,
    limiter: Arc<RateLimiter>,
    auth_limiter: Arc<RateLimiter>,
    /// False once shutdown begins (readiness turns 503).
    pub ready: Arc<AtomicBool>,
    session_ttl: Duration,
    trust_forwarded_for: bool,
    request_timeout: Duration,
}

/// Connects the pool (with timeouts) and optionally runs migrations.
///
/// # Errors
/// Connection, migration or hashing setup failures.
pub async fn build_state(cfg: &Config) -> anyhow::Result<AppState> {
    let pool = PgPoolOptions::new()
        .max_connections(cfg.db_max_connections)
        .acquire_timeout(Duration::from_secs(cfg.db_acquire_timeout_secs))
        .connect(cfg.database_url.expose())
        .await
        .map_err(|e| anyhow::anyhow!("cannot connect to the database: {e}"))?; // sqlx errors don't include the password
    if cfg.run_migrations {
        MIGRATOR.run(&pool).await?;
    }
    let per_sec = f64::from(cfg.rate_limit_per_sec.max(1));
    let per_min = f64::from(cfg.auth_rate_limit_per_min.max(1));
    Ok(AppState {
        passwords: Passwords::new(cfg.password_hash_concurrency)
            .await
            .map_err(|e| anyhow::anyhow!("{e}"))?,
        pool,
        limiter: Arc::new(RateLimiter::new(per_sec * 2.0, per_sec, 100_000)),
        auth_limiter: Arc::new(RateLimiter::new(per_min, per_min / 60.0, 100_000)),
        ready: Arc::new(AtomicBool::new(true)),
        session_ttl: Duration::from_secs(u64::from(cfg.session_ttl_hours) * 3600),
        trust_forwarded_for: cfg.trust_forwarded_for,
        request_timeout: cfg.request_timeout(),
    })
}

fn client_ip(trust_forwarded_for: bool, req: &Request, peer: SocketAddr) -> IpAddr {
    if trust_forwarded_for {
        // The last entry was appended by our own proxy; earlier ones are client-controlled.
        let forwarded = req
            .headers()
            .get("x-forwarded-for")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.rsplit(',').next())
            .and_then(|ip| ip.trim().parse().ok());
        if let Some(ip) = forwarded {
            return ip;
        }
    }
    peer.ip()
}

async fn limit(limiter: &RateLimiter, ip: IpAddr, req: Request, next: Next) -> Response {
    match limiter.check(ip, Instant::now()) {
        Ok(()) => next.run(req).await,
        Err(retry_after_secs) => ApiError::RateLimited { retry_after_secs }.into_response(),
    }
}

async fn rate_limit(
    State(s): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    req: Request,
    next: Next,
) -> Response {
    let ip = client_ip(s.trust_forwarded_for, &req, peer);
    limit(&s.limiter, ip, req, next).await
}

async fn auth_rate_limit(
    State(s): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    req: Request,
    next: Next,
) -> Response {
    let ip = client_ip(s.trust_forwarded_for, &req, peer);
    limit(&s.auth_limiter, ip, req, next).await
}

/// The application router. Serve it with `into_make_service_with_connect_info::<SocketAddr>()`
/// (the rate limiter needs the peer address).
pub fn router(state: AppState) -> Router {
    let x_request_id = HeaderName::from_static("x-request-id");
    let auth_routes = Router::new()
        .route("/v1/auth/register", post(routes::auth::register))
        .route("/v1/auth/login", post(routes::auth::login))
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            auth_rate_limit,
        ));
    let api = Router::new()
        .merge(auth_routes)
        .route("/v1/auth/logout", post(routes::auth::logout))
        .route("/v1/me", get(routes::auth::me))
        .route(
            "/v1/tasks",
            get(routes::tasks::list).post(routes::tasks::create),
        )
        .route(
            "/v1/tasks/{id}",
            get(routes::tasks::get_one)
                .patch(routes::tasks::update)
                .delete(routes::tasks::delete),
        )
        .route("/v1/admin/users", get(routes::admin::users))
        .route_layer(middleware::from_fn_with_state(state.clone(), rate_limit));
    let timeout = state.request_timeout;
    Router::new()
        .merge(api)
        // Probes and the spec are not rate limited: orchestrators poll them constantly.
        .route("/health/live", get(routes::health::live))
        .route("/health/ready", get(routes::health::ready))
        .route("/openapi.json", get(|| async { ([(axum::http::header::CONTENT_TYPE, "application/json")], OPENAPI) }))
        .fallback(|| async { ApiError::NotFound })
        // ANCHOR: middleware
        .layer(DefaultBodyLimit::max(64 * 1024))
        .layer(TimeoutLayer::with_status_code(StatusCode::SERVICE_UNAVAILABLE, timeout))
        .layer(PropagateRequestIdLayer::new(x_request_id.clone()))
        .layer(TraceLayer::new_for_http().make_span_with(|req: &Request| {
            let id = req.headers().get("x-request-id").and_then(|v| v.to_str().ok()).unwrap_or("-");
            // Path only: query strings can carry personal data. Never the Authorization header.
            tracing::info_span!("request", method = %req.method(), path = %req.uri().path(), request_id = %id)
        }).on_response(DefaultOnResponse::new().level(tracing::Level::INFO)))
        .layer(SetRequestIdLayer::new(x_request_id, MakeRequestUuid))
        // ANCHOR_END: middleware
        .with_state(state)
}

/// Serves until SIGTERM/Ctrl-C, then: readiness → 503, stop accepting, finish in-flight requests
/// (at most `grace`), close the pool.
///
/// # Errors
/// Bind or serve failures.
pub async fn serve(cfg: Config) -> anyhow::Result<()> {
    let state = build_state(&cfg).await?;
    let listener = tokio::net::TcpListener::bind(cfg.bind).await?;
    tracing::info!(addr = %listener.local_addr()?, "listening");
    let (ready, pool) = (Arc::clone(&state.ready), state.pool.clone());
    let (stop_tx, stop_rx) = tokio::sync::watch::channel(false);
    let server = axum::serve(
        listener,
        router(state).into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(async move {
        shutdown_signal().await;
        tracing::info!("shutdown requested: draining");
        ready.store(false, Ordering::Relaxed);
        let _ = stop_tx.send(true); // receiver lives until the grace timer below is done
    });
    let grace = Duration::from_secs(cfg.shutdown_grace_secs);
    let mut stop_rx = stop_rx;
    tokio::select! {
        r = server => r?,
        () = async {
            let _ = stop_rx.wait_for(|stopped| *stopped).await; // sender dropped means the server ended
            tokio::time::sleep(grace).await;
        } => tracing::warn!("grace period over; dropping open connections"),
    }
    pool.close().await;
    tracing::info!("stopped");
    Ok(())
}

async fn shutdown_signal() {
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

/// Gives a user the admin role (operational command; there is no API for it on purpose).
///
/// # Errors
/// Database errors, or no such user.
pub async fn promote(pool: &PgPool, email: &str) -> anyhow::Result<()> {
    let done = sqlx::query("UPDATE users SET role = 'admin' WHERE lower(email) = lower($1)")
        .bind(email)
        .execute(pool)
        .await?;
    anyhow::ensure!(done.rows_affected() == 1, "no user with that email");
    Ok(())
}
