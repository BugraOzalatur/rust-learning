//! Operational behaviour, tested in-process.

use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use my_service::{AppState, router};
use std::sync::atomic::Ordering;
use std::time::Duration;
use tower::ServiceExt;

async fn get(
    app: &axum::Router,
    uri: &str,
    request_id: Option<&str>,
) -> (StatusCode, Option<String>, String) {
    let mut b = Request::builder().uri(uri);
    if let Some(id) = request_id {
        b = b.header("x-request-id", id);
    }
    let resp = app
        .clone()
        .oneshot(b.body(Body::empty()).expect("valid"))
        .await
        .expect("infallible");
    let status = resp.status();
    let id = resp
        .headers()
        .get("x-request-id")
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    let body = String::from_utf8(
        resp.into_body()
            .collect()
            .await
            .expect("body")
            .to_bytes()
            .to_vec(),
    )
    .expect("utf-8");
    (status, id, body)
}

#[tokio::test]
async fn health_reports_service_and_version() {
    let app = router(AppState::new("orders"), Duration::from_secs(5));
    let (s, _, body) = get(&app, "/health", None).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(
        body,
        format!(
            r#"{{"status":"ok","service":"orders","version":"{}"}}"#,
            env!("CARGO_PKG_VERSION")
        )
    );
}

#[tokio::test]
async fn readiness_flips_during_shutdown_but_liveness_does_not() {
    let state = AppState::new("orders");
    let app = router(state.clone(), Duration::from_secs(5));
    assert_eq!(get(&app, "/ready", None).await.0, StatusCode::OK);
    state.ready.store(false, Ordering::Release);
    assert_eq!(
        get(&app, "/ready", None).await.0,
        StatusCode::SERVICE_UNAVAILABLE
    );
    assert_eq!(get(&app, "/health", None).await.0, StatusCode::OK);
}

#[tokio::test]
async fn request_ids_are_generated_unique_and_propagated() {
    let app = router(AppState::new("orders"), Duration::from_secs(5));
    let (_, a, _) = get(&app, "/api/v1/echo/hi", None).await;
    let (_, b, body) = get(&app, "/api/v1/echo/hi", None).await;
    assert_eq!(body, "hi");
    let (a, b) = (a.expect("generated"), b.expect("generated"));
    assert_ne!(a, b);
    let (_, kept, _) = get(&app, "/health", Some("client-abc")).await;
    assert_eq!(
        kept.as_deref(),
        Some("client-abc"),
        "an incoming id is propagated"
    );
}
