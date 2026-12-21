//! Tests call the router in-process with `tower::ServiceExt::oneshot`: no sockets, fast, deterministic.

use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use my_api::{AppState, router};
use serde_json::{Value, json};
use tower::ServiceExt;

async fn call(
    app: &axum::Router,
    method: &str,
    uri: &str,
    body: Option<&str>,
) -> (StatusCode, Value) {
    let req = Request::builder()
        .method(method)
        .uri(uri)
        .header("content-type", "application/json")
        .body(body.map_or_else(Body::empty, |b| Body::from(b.to_owned())))
        .expect("valid request");
    let resp = app.clone().oneshot(req).await.expect("infallible");
    let status = resp.status();
    let bytes = resp.into_body().collect().await.expect("body").to_bytes();
    let json = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes)
            .unwrap_or(Value::String(String::from_utf8_lossy(&bytes).into()))
    };
    (status, json)
}

#[tokio::test]
async fn crud_round_trip() {
    let app = router(AppState::default());
    let (s, created) = call(
        &app,
        "POST",
        "/notes",
        Some(r#"{"title":"  First  ","body":"hello"}"#),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED);
    assert_eq!(created, json!({"id":1,"title":"First","body":"hello"}));

    let (s, got) = call(&app, "GET", "/notes/1", None).await;
    assert_eq!((s, got), (StatusCode::OK, created));

    let (s, _) = call(&app, "DELETE", "/notes/1", None).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (s, body) = call(&app, "GET", "/notes/1", None).await;
    assert_eq!(
        (s, body),
        (StatusCode::NOT_FOUND, json!({"error":"not_found"}))
    );
}

#[tokio::test]
async fn validation_and_malformed_input_give_structured_errors() {
    let app = router(AppState::default());
    let (s, body) = call(&app, "POST", "/notes", Some(r#"{"title":"   "}"#)).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["fields"][0]["field"], "title");

    let (s, body) = call(
        &app,
        "POST",
        "/notes",
        Some(r#"{"title":"x","tilte":"typo"}"#),
    )
    .await;
    assert_eq!(
        s,
        StatusCode::UNPROCESSABLE_ENTITY,
        "unknown fields are rejected: {body}"
    );

    let (s, body) = call(&app, "POST", "/notes", Some("{not json")).await;
    assert_eq!(
        (s, &body["error"]),
        (StatusCode::BAD_REQUEST, &json!("bad_request"))
    );
}

#[tokio::test]
async fn oversized_bodies_are_rejected() {
    let app = router(AppState::default());
    let huge = format!(
        r#"{{"title":"x","body":"{}"}}"#,
        "a".repeat(my_api::MAX_BODY_BYTES + 1)
    );
    let (s, _) = call(&app, "POST", "/notes", Some(&huge)).await;
    assert_eq!(s, StatusCode::PAYLOAD_TOO_LARGE);
}

#[tokio::test]
async fn pagination_is_bounded() {
    let app = router(AppState::default());
    for i in 0..5 {
        call(
            &app,
            "POST",
            "/notes",
            Some(&format!(r#"{{"title":"n{i}"}}"#)),
        )
        .await;
    }
    let (_, page) = call(&app, "GET", "/notes?limit=2&offset=1", None).await;
    let titles: Vec<&str> = page
        .as_array()
        .expect("array")
        .iter()
        .map(|n| n["title"].as_str().expect("str"))
        .collect();
    assert_eq!(titles, ["n1", "n2"]);
    let (_, all) = call(&app, "GET", "/notes?limit=100000", None).await;
    assert_eq!(all.as_array().expect("array").len(), 5);
    let (s, _) = call(&app, "GET", "/notes?limit=-1", None).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn health() {
    let app = router(AppState::default());
    let req = Request::builder()
        .uri("/health")
        .body(Body::empty())
        .expect("valid");
    let resp = app.oneshot(req).await.expect("infallible");
    assert_eq!(resp.status(), StatusCode::OK);
}
