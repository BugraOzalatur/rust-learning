//! HTTP API: submit, inspect, cancel, retry and delete jobs; queue statistics and metrics.

use crate::job::{Job, NewJob, Status};
use crate::store::{CancelOutcome, ListFilter, Store, StoreError, Submitted};
use axum::extract::rejection::{JsonRejection, QueryRejection};
use axum::extract::{DefaultBodyLimit, Path, Query, Request, State};
use axum::http::{HeaderMap, HeaderName, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::fmt::Write as _;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use time::OffsetDateTime;
use tower_http::request_id::{MakeRequestUuid, PropagateRequestIdLayer, SetRequestIdLayer};
use tower_http::timeout::TimeoutLayer;
use tower_http::trace::{DefaultOnResponse, TraceLayer};
use uuid::Uuid;

/// The OpenAPI 3.1 description served at `/openapi.json`.
pub const OPENAPI: &str = include_str!("../openapi.json");

/// Every route, as `(method, path)`. A test checks this list against `openapi.json`.
pub const ROUTES: &[(&str, &str)] = &[
    ("GET", "/health/live"),
    ("GET", "/health/ready"),
    ("GET", "/openapi.json"),
    ("GET", "/metrics"),
    ("POST", "/v1/jobs"),
    ("GET", "/v1/jobs"),
    ("GET", "/v1/jobs/{id}"),
    ("DELETE", "/v1/jobs/{id}"),
    ("POST", "/v1/jobs/{id}/cancel"),
    ("POST", "/v1/jobs/{id}/retry"),
    ("GET", "/v1/stats"),
];

/// Largest accepted request body.
pub const MAX_BODY: usize = 256 * 1024;

/// API state.
#[derive(Debug, Clone)]
pub struct ApiState {
    store: Store,
    /// SHA-256 of the bearer token required on `/v1/*`; `None` disables authentication.
    token_hash: Option<[u8; 32]>,
    /// False once shutdown begins.
    pub ready: Arc<AtomicBool>,
    request_timeout: Duration,
}

impl ApiState {
    /// State for [`router`]. `api_token: None` leaves `/v1/*` unauthenticated (private networks only).
    #[must_use]
    pub fn new(store: Store, api_token: Option<&str>, request_timeout: Duration) -> Self {
        Self {
            store,
            token_hash: api_token.map(sha256),
            ready: Arc::new(AtomicBool::new(true)),
            request_timeout,
        }
    }
}

fn sha256(s: &str) -> [u8; 32] {
    let d = aws_lc_rs::digest::digest(&aws_lc_rs::digest::SHA256, s.as_bytes());
    let mut out = [0; 32];
    out.copy_from_slice(d.as_ref());
    out
}

// ---- errors ---------------------------------------------------------------------------------

/// API errors as `{"error": {"code", "message", "fields"?}}`. Internal details are logged only.
#[derive(Debug)]
pub enum ApiError {
    /// 400.
    BadRequest(String),
    /// 401.
    Unauthorized,
    /// 404.
    NotFound,
    /// 409.
    Conflict(&'static str),
    /// 413.
    PayloadTooLarge,
    /// 422 with every failing field.
    Validation(Vec<(&'static str, &'static str)>),
    /// 503.
    Unavailable,
    /// 500.
    Internal(String),
}

impl From<sqlx::Error> for ApiError {
    fn from(e: sqlx::Error) -> Self {
        match e {
            sqlx::Error::PoolTimedOut => Self::Unavailable,
            other => Self::Internal(other.to_string()),
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let (status, code, message, fields) = match self {
            Self::BadRequest(m) => (StatusCode::BAD_REQUEST, "invalid_request", m, None),
            Self::Unauthorized => (
                StatusCode::UNAUTHORIZED,
                "unauthorized",
                "missing or invalid bearer token".into(),
                None,
            ),
            Self::NotFound => (StatusCode::NOT_FOUND, "not_found", "not found".into(), None),
            Self::Conflict(m) => (StatusCode::CONFLICT, "conflict", m.into(), None),
            Self::PayloadTooLarge => (
                StatusCode::PAYLOAD_TOO_LARGE,
                "payload_too_large",
                "request body too large".into(),
                None,
            ),
            Self::Validation(f) => {
                let fields: Vec<Value> = f
                    .into_iter()
                    .map(|(field, message)| json!({"field": field, "message": message}))
                    .collect();
                (
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "validation_failed",
                    "validation failed".into(),
                    Some(fields),
                )
            }
            Self::Unavailable => (
                StatusCode::SERVICE_UNAVAILABLE,
                "unavailable",
                "temporarily unavailable".into(),
                None,
            ),
            Self::Internal(detail) => {
                tracing::error!(error = %detail, "internal error");
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "internal",
                    "internal error".into(),
                    None,
                )
            }
        };
        let mut body = json!({"error": {"code": code, "message": message}});
        if let Some(f) = fields {
            body["error"]["fields"] = Value::Array(f);
        }
        let mut res = (status, Json(body)).into_response();
        if status == StatusCode::UNAUTHORIZED {
            res.headers_mut().insert(
                header::WWW_AUTHENTICATE,
                header::HeaderValue::from_static("Bearer"),
            );
        }
        res
    }
}

fn body<T>(r: Result<Json<T>, JsonRejection>) -> Result<T, ApiError> {
    r.map(|Json(v)| v).map_err(|e| {
        // The body limit surfaces as a JSON rejection; keep its 413.
        if e.status() == StatusCode::PAYLOAD_TOO_LARGE {
            ApiError::PayloadTooLarge
        } else {
            ApiError::BadRequest(e.body_text())
        }
    })
}

fn query<T>(r: Result<Query<T>, QueryRejection>) -> Result<T, ApiError> {
    r.map(|Query(v)| v)
        .map_err(|e| ApiError::BadRequest(e.body_text()))
}

fn job_id(
    r: Result<Path<Uuid>, axum::extract::rejection::PathRejection>,
) -> Result<Uuid, ApiError> {
    r.map(|Path(id)| id)
        .map_err(|_| ApiError::BadRequest("job id must be a UUID".into()))
}

// ---- handlers -------------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SubmitBody {
    queue: Option<String>,
    kind: String,
    #[serde(default)]
    payload: Value,
    priority: Option<i16>,
    max_attempts: Option<i32>,
    #[serde(default, with = "time::serde::rfc3339::option")]
    run_at: Option<OffsetDateTime>,
}

async fn submit(
    State(s): State<ApiState>,
    headers: HeaderMap,
    b: Result<Json<SubmitBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    let b = body(b)?;
    let key = match headers.get("idempotency-key") {
        Some(v) => Some(
            v.to_str()
                .map_err(|_| ApiError::BadRequest("Idempotency-Key must be visible ASCII".into()))?
                .to_owned(),
        ),
        None => None,
    };
    let mut job = NewJob::new(b.queue.as_deref().unwrap_or("default"), &b.kind, b.payload);
    job.priority = b.priority.unwrap_or(0);
    job.max_attempts = b.max_attempts.unwrap_or(job.max_attempts);
    job.run_at = b.run_at;
    job.idempotency_key = key;
    let problems = job.problems();
    if !problems.is_empty() {
        return Err(ApiError::Validation(problems));
    }
    match s.store.submit(&job).await {
        Ok(Submitted::Created(j)) => {
            let location = format!("/v1/jobs/{}", j.id);
            Ok((StatusCode::CREATED, [(header::LOCATION, location)], Json(j)).into_response())
        }
        Ok(Submitted::Existing(j)) => Ok((StatusCode::OK, Json(j)).into_response()),
        Err(StoreError::IdempotencyConflict(_)) => Err(ApiError::Conflict(
            "Idempotency-Key already used for a different job",
        )),
        Err(StoreError::Db(e)) => Err(e.into()),
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ListQuery {
    queue: Option<String>,
    status: Option<String>,
    limit: Option<i64>,
    cursor: Option<String>,
}

#[derive(Debug, Serialize)]
struct Page {
    items: Vec<Job>,
    #[serde(skip_serializing_if = "Option::is_none")]
    next_cursor: Option<String>,
}

/// `"<unix micros>.<uuid>"` of the last row: an opaque keyset position.
fn encode_cursor(j: &Job) -> String {
    format!("{}.{}", j.created_at.unix_timestamp_nanos() / 1000, j.id)
}

fn decode_cursor(c: &str) -> Option<(OffsetDateTime, Uuid)> {
    let (micros, id) = c.split_once('.')?;
    let micros: i128 = micros.parse().ok()?;
    let at = OffsetDateTime::from_unix_timestamp_nanos(micros.checked_mul(1000)?).ok()?;
    Some((at, id.parse().ok()?))
}

async fn list(
    State(s): State<ApiState>,
    q: Result<Query<ListQuery>, QueryRejection>,
) -> Result<Json<Page>, ApiError> {
    let q = query(q)?;
    let mut problems = Vec::new();
    let status = match q.status.as_deref() {
        None => None,
        Some(v) => {
            let parsed = Status::parse(v);
            if parsed.is_none() {
                problems.push((
                    "status",
                    "must be queued, running, succeeded, cancelled or dead",
                ));
            }
            parsed
        }
    };
    let limit = q.limit.unwrap_or(50);
    if !(1..=200).contains(&limit) {
        problems.push(("limit", "must be between 1 and 200"));
    }
    let before = match q.cursor.as_deref() {
        None => None,
        Some(c) => {
            let d = decode_cursor(c);
            if d.is_none() {
                problems.push(("cursor", "invalid cursor"));
            }
            d
        }
    };
    if !problems.is_empty() {
        return Err(ApiError::Validation(problems));
    }
    let mut items = s
        .store
        .list(&ListFilter {
            queue: q.queue,
            status,
            before,
            limit: limit + 1,
        })
        .await?;
    let more = items.len() > usize::try_from(limit).unwrap_or(usize::MAX);
    items.truncate(usize::try_from(limit).unwrap_or(usize::MAX));
    let next_cursor = if more {
        items.last().map(encode_cursor)
    } else {
        None
    };
    Ok(Json(Page { items, next_cursor }))
}

async fn get_job(
    State(s): State<ApiState>,
    id: Result<Path<Uuid>, axum::extract::rejection::PathRejection>,
) -> Result<Json<Job>, ApiError> {
    s.store
        .get(job_id(id)?)
        .await?
        .map(Json)
        .ok_or(ApiError::NotFound)
}

async fn delete_job(
    State(s): State<ApiState>,
    id: Result<Path<Uuid>, axum::extract::rejection::PathRejection>,
) -> Result<StatusCode, ApiError> {
    match s.store.delete_finished(job_id(id)?).await? {
        Some(true) => Ok(StatusCode::NO_CONTENT),
        Some(false) => Err(ApiError::Conflict(
            "only finished jobs can be deleted; cancel it first",
        )),
        None => Err(ApiError::NotFound),
    }
}

async fn cancel(
    State(s): State<ApiState>,
    id: Result<Path<Uuid>, axum::extract::rejection::PathRejection>,
) -> Result<Response, ApiError> {
    match s.store.cancel(job_id(id)?).await? {
        CancelOutcome::Cancelled(j) => Ok((StatusCode::OK, Json(j)).into_response()),
        CancelOutcome::Requested(j) => Ok((StatusCode::ACCEPTED, Json(j)).into_response()),
        CancelOutcome::AlreadyFinished(_) => Err(ApiError::Conflict("job already finished")),
        CancelOutcome::NotFound => Err(ApiError::NotFound),
    }
}

async fn retry(
    State(s): State<ApiState>,
    id: Result<Path<Uuid>, axum::extract::rejection::PathRejection>,
) -> Result<Json<Job>, ApiError> {
    let id = job_id(id)?;
    match s.store.retry(id).await? {
        Some(j) => Ok(Json(j)),
        None if s.store.get(id).await?.is_some() => Err(ApiError::Conflict(
            "only dead or cancelled jobs can be retried",
        )),
        None => Err(ApiError::NotFound),
    }
}

async fn stats(State(s): State<ApiState>) -> Result<Json<Value>, ApiError> {
    let counts = s.store.counts().await?;
    let oldest: serde_json::Map<String, Value> = s
        .store
        .oldest_ready_age()
        .await?
        .into_iter()
        .map(|(q, secs)| (q, json!(secs)))
        .collect();
    Ok(Json(
        json!({"counts": counts, "oldest_ready_seconds": oldest}),
    ))
}

/// Queue gauges. Label values need no escaping: queue names are `[a-z0-9_-]` (CHECK constraint).
async fn metrics(State(s): State<ApiState>) -> Result<Response, ApiError> {
    let mut out = String::from(
        "# HELP jobs_queue_jobs Jobs by queue and status.\n# TYPE jobs_queue_jobs gauge\n",
    );
    for c in s.store.counts().await? {
        let _ = writeln!(
            out,
            "jobs_queue_jobs{{queue=\"{}\",status=\"{}\"}} {}",
            c.queue, c.status, c.count
        );
    }
    out.push_str("# HELP jobs_queue_oldest_ready_seconds Age of the oldest job ready to run.\n# TYPE jobs_queue_oldest_ready_seconds gauge\n");
    for (q, secs) in s.store.oldest_ready_age().await? {
        let _ = writeln!(
            out,
            "jobs_queue_oldest_ready_seconds{{queue=\"{q}\"}} {secs}"
        );
    }
    Ok(([(header::CONTENT_TYPE, "text/plain; version=0.0.4")], out).into_response())
}

async fn ready(State(s): State<ApiState>) -> Response {
    if !s.ready.load(Ordering::Relaxed) {
        return (StatusCode::SERVICE_UNAVAILABLE, "shutting down").into_response();
    }
    let ping = tokio::time::timeout(
        Duration::from_secs(1),
        sqlx::query("SELECT 1").execute(s.store.pool()),
    )
    .await;
    match ping {
        Ok(Ok(_)) => (StatusCode::OK, "ready").into_response(),
        _ => (StatusCode::SERVICE_UNAVAILABLE, "database unavailable").into_response(),
    }
}

async fn require_token(State(s): State<ApiState>, req: Request, next: Next) -> Response {
    let Some(expected) = s.token_hash else {
        return next.run(req).await;
    };
    let presented = req
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "));
    // Comparing fixed-size hashes in constant time leaks neither content nor length.
    let ok = presented.is_some_and(|t| {
        aws_lc_rs::constant_time::verify_slices_are_equal(&sha256(t), &expected).is_ok()
    });
    if ok {
        next.run(req).await
    } else {
        ApiError::Unauthorized.into_response()
    }
}

/// The API router.
pub fn router(state: ApiState) -> Router {
    let x_request_id = HeaderName::from_static("x-request-id");
    let v1 = Router::new()
        .route("/v1/jobs", post(submit).get(list))
        .route("/v1/jobs/{id}", get(get_job).delete(delete_job))
        .route("/v1/jobs/{id}/cancel", post(cancel))
        .route("/v1/jobs/{id}/retry", post(retry))
        .route("/v1/stats", get(stats))
        .route_layer(middleware::from_fn_with_state(state.clone(), require_token));
    let timeout = state.request_timeout;
    Router::new()
        .merge(v1)
        .route("/health/live", get(|| async { "ok" }))
        .route("/health/ready", get(ready))
        .route("/metrics", get(metrics))
        .route("/openapi.json", get(|| async { ([(header::CONTENT_TYPE, "application/json")], OPENAPI) }))
        .fallback(|| async { ApiError::NotFound })
        .layer(DefaultBodyLimit::max(MAX_BODY))
        .layer(TimeoutLayer::with_status_code(StatusCode::SERVICE_UNAVAILABLE, timeout))
        .layer(PropagateRequestIdLayer::new(x_request_id.clone()))
        .layer(
            TraceLayer::new_for_http()
                .make_span_with(|req: &Request| {
                    let id = req.headers().get("x-request-id").and_then(|v| v.to_str().ok()).unwrap_or("-");
                    tracing::info_span!("request", method = %req.method(), path = %req.uri().path(), request_id = %id)
                })
                .on_response(DefaultOnResponse::new().level(tracing::Level::INFO)),
        )
        .layer(SetRequestIdLayer::new(x_request_id, MakeRequestUuid))
        .with_state(state)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cursor_round_trips_and_rejects_garbage() {
        let at =
            OffsetDateTime::from_unix_timestamp_nanos(1_765_000_000_123_456_000).expect("time");
        let id = Uuid::new_v4();
        let c = format!("{}.{id}", at.unix_timestamp_nanos() / 1000);
        assert_eq!(decode_cursor(&c), Some((at, id)));
        for bad in [
            "",
            "x.y",
            "1.not-a-uuid",
            "99999999999999999999999999999999999999.00000000-0000-0000-0000-000000000000",
        ] {
            assert_eq!(decode_cursor(bad), None, "{bad}");
        }
    }
}
