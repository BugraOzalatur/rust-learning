//! The client against an in-process server that implements the notes contract and injects
//! faults on demand. No mocking library: a real HTTP server on an ephemeral port.
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::routing::get;
use axum::{Json, Router};
use notes_client::{ApiError, Client, NewNote, Retry};
use serde_json::json;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Default)]
struct Faults {
    fail_next: AtomicU32,     // respond 503 this many times
    throttle_next: AtomicU32, // respond 429 + Retry-After: 1 this many times
    slow: AtomicU32,          // sleep 5 s this many times
    hits: AtomicU32,
}

#[derive(Clone, Default)]
struct S {
    notes: Arc<Mutex<Vec<serde_json::Value>>>,
    faults: Arc<Faults>,
}

/// Decrements if positive; returns whether it did. (Explicit CAS loop: `fetch_update` is
/// deprecated on new toolchains and its replacement `try_update` is newer than our MSRV.)
fn take(a: &AtomicU32) -> bool {
    let mut cur = a.load(Ordering::SeqCst);
    while cur > 0 {
        match a.compare_exchange(cur, cur - 1, Ordering::SeqCst, Ordering::SeqCst) {
            Ok(_) => return true,
            Err(actual) => cur = actual,
        }
    }
    false
}

async fn inject(f: &Faults) -> Option<axum::response::Response> {
    f.hits.fetch_add(1, Ordering::SeqCst);
    if take(&f.slow) {
        tokio::time::sleep(Duration::from_secs(5)).await;
    }
    if take(&f.fail_next) {
        return Some(
            (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(json!({"error": "internal"})),
            )
                .into_response(),
        );
    }
    if take(&f.throttle_next) {
        let mut h = HeaderMap::new();
        h.insert("retry-after", "1".parse().ok()?);
        return Some((StatusCode::TOO_MANY_REQUESTS, h).into_response());
    }
    None
}

async fn list(State(s): State<S>) -> axum::response::Response {
    if let Some(r) = inject(&s.faults).await {
        return r;
    }
    Json(s.notes.lock().expect("lock").clone()).into_response()
}

async fn create(State(s): State<S>, Json(v): Json<serde_json::Value>) -> axum::response::Response {
    if let Some(r) = inject(&s.faults).await {
        return r;
    }
    let title = v["title"].as_str().unwrap_or_default().to_owned();
    if title.trim().is_empty() {
        let body = json!({"error": "validation_failed", "fields": [{"field": "title", "message": "must not be empty"}]});
        return (StatusCode::UNPROCESSABLE_ENTITY, Json(body)).into_response();
    }
    let mut notes = s.notes.lock().expect("lock");
    let note = json!({"id": notes.len() + 1, "title": title, "body": v["body"]});
    notes.push(note.clone());
    (StatusCode::CREATED, Json(note)).into_response()
}

async fn get_one(State(s): State<S>, Path(id): Path<u64>) -> axum::response::Response {
    if let Some(r) = inject(&s.faults).await {
        return r;
    }
    let notes = s.notes.lock().expect("lock");
    match notes.iter().find(|n| n["id"] == id) {
        Some(n) => Json(n.clone()).into_response(),
        None => (StatusCode::NOT_FOUND, Json(json!({"error": "not_found"}))).into_response(),
    }
}

async fn delete(State(s): State<S>, Path(id): Path<u64>) -> axum::response::Response {
    if let Some(r) = inject(&s.faults).await {
        return r;
    }
    let mut notes = s.notes.lock().expect("lock");
    let before = notes.len();
    notes.retain(|n| n["id"] != id);
    if notes.len() == before {
        StatusCode::NOT_FOUND.into_response()
    } else {
        StatusCode::NO_CONTENT.into_response()
    }
}

async fn server() -> (String, S) {
    let s = S::default();
    let app = Router::new()
        .route("/notes", get(list).post(create))
        .route("/notes/{id}", get(get_one).delete(delete))
        .with_state(s.clone());
    let l = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let addr = l.local_addr().expect("addr");
    tokio::spawn(async move { axum::serve(l, app).await });
    (format!("http://{addr}/"), s)
}

fn fast_retry() -> Retry {
    Retry {
        max_attempts: 3,
        base: Duration::from_millis(10),
        max: Duration::from_millis(1500),
    }
}

#[tokio::test]
async fn crud_and_typed_errors() {
    let (url, _s) = server().await;
    let c = Client::new(&url, Duration::from_secs(2), fast_retry()).unwrap();
    let n = c
        .create(&NewNote {
            title: "hello",
            body: "world",
        })
        .await
        .unwrap();
    assert_eq!(c.get(n.id).await.unwrap(), n);
    assert_eq!(c.list().await.unwrap(), std::slice::from_ref(&n));
    match c
        .create(&NewNote {
            title: " ",
            body: "",
        })
        .await
    {
        Err(ApiError::Validation(f)) => assert_eq!(
            (f[0].field.as_str(), f[0].message.as_str()),
            ("title", "must not be empty")
        ),
        other => panic!("{other:?}"),
    }
    c.delete(n.id).await.unwrap();
    assert!(matches!(c.get(n.id).await, Err(ApiError::NotFound)));
    assert!(matches!(c.delete(n.id).await, Err(ApiError::NotFound)));
}

#[tokio::test]
async fn idempotent_requests_retry_post_does_not() {
    let (url, s) = server().await;
    let c = Client::new(&url, Duration::from_secs(2), fast_retry()).unwrap();
    s.faults.fail_next.store(2, Ordering::SeqCst);
    assert!(c.list().await.is_ok(), "GET retried through two 503s");
    assert_eq!(s.faults.hits.load(Ordering::SeqCst), 3);

    s.faults.fail_next.store(1, Ordering::SeqCst);
    s.faults.hits.store(0, Ordering::SeqCst);
    assert!(matches!(
        c.create(&NewNote {
            title: "x",
            body: ""
        })
        .await,
        Err(ApiError::Unavailable { attempts: 1, .. })
    ));
    assert_eq!(
        s.faults.hits.load(Ordering::SeqCst),
        1,
        "POST sent exactly once"
    );

    s.faults.fail_next.store(10, Ordering::SeqCst);
    match c.list().await {
        Err(ApiError::Unavailable { attempts: 3, last }) => assert!(last.contains("503"), "{last}"),
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn retry_after_and_timeouts() {
    let (url, s) = server().await;
    let c = Client::new(&url, Duration::from_millis(500), fast_retry()).unwrap();
    s.faults.throttle_next.store(1, Ordering::SeqCst);
    let t0 = std::time::Instant::now();
    c.list().await.unwrap();
    assert!(
        t0.elapsed() >= Duration::from_millis(950),
        "waited for Retry-After: {:?}",
        t0.elapsed()
    );

    s.faults.slow.store(1, Ordering::SeqCst); // first attempt exceeds the 500 ms timeout
    assert!(c.list().await.is_ok(), "timed-out GET retried");
    s.faults.slow.store(5, Ordering::SeqCst);
    match c.list().await {
        Err(ApiError::Unavailable { last, .. }) => assert_eq!(last, "timed out"),
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn connection_refused_and_bad_config() {
    // Bind then drop to get a port with nothing listening.
    let port = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let c = Client::new(
        &format!("http://127.0.0.1:{port}/"),
        Duration::from_secs(1),
        fast_retry(),
    )
    .unwrap();
    match c.list().await {
        Err(ApiError::Unavailable { attempts: 3, last }) => {
            assert!(last.starts_with("connection failed"), "{last}");
        }
        other => panic!("{other:?}"),
    }
    assert!(matches!(
        Client::new("ftp://x", Duration::from_secs(1), Retry::default()),
        Err(ApiError::Config(_))
    ));
    assert!(matches!(
        Client::new("not a url", Duration::from_secs(1), Retry::default()),
        Err(ApiError::Config(_))
    ));
}
