//! End-to-end: real proxy, real in-process upstreams, real sockets.
use axum::Router;
use axum::body::Body;
use axum::extract::Request;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use reverse_proxy::{Config, Proxy};
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use tokio::sync::Notify;

async fn serve(app: Router) -> reqwest::Url {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let addr = listener.local_addr().expect("addr");
    tokio::spawn(async move {
        axum::serve(
            listener,
            app.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .expect("serve");
    });
    format!("http://{addr}/").parse().expect("url")
}

/// Echo upstream: returns what it received as JSON; counts hits.
async fn echo(name: &'static str) -> (reqwest::Url, Arc<AtomicU64>) {
    let hits = Arc::new(AtomicU64::new(0));
    let h = Arc::clone(&hits);
    let app = Router::new().fallback(move |req: Request| {
        let h = Arc::clone(&h);
        async move {
            h.fetch_add(1, Ordering::SeqCst);
            let (parts, body) = req.into_parts();
            let body = axum::body::to_bytes(body, 1 << 20).await.expect("body");
            let headers: serde_json::Map<String, serde_json::Value> = parts
                .headers
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_str().unwrap_or("?").into()))
                .collect();
            let json = serde_json::json!({
                "upstream": name,
                "method": parts.method.as_str(),
                "uri": parts.uri.to_string(),
                "headers": headers,
                "body": String::from_utf8_lossy(&body),
            });
            let mut resp = axum::Json(json).into_response();
            let h = resp.headers_mut();
            h.insert("x-upstream", name.parse().expect("valid"));
            h.insert("connection", "x-upstream-hop".parse().expect("valid"));
            h.insert("x-upstream-hop", "1".parse().expect("valid"));
            resp
        }
    });
    (serve(app).await, hits)
}

/// A URL nothing listens on (connection refused).
async fn dead() -> reqwest::Url {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let addr = l.local_addr().expect("addr");
    drop(l);
    format!("http://{addr}/").parse().expect("url")
}

async fn proxy(cfg: Config) -> (String, Arc<Proxy>) {
    let p = Proxy::new(cfg).expect("proxy");
    let url = serve(p.router()).await;
    (url.as_str().trim_end_matches('/').to_owned(), p)
}

fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(10))
        .build()
        .expect("client")
}

#[tokio::test]
async fn forwards_requests_and_rewrites_headers() {
    let (up, _) = echo("a").await;
    let (base, _) = proxy(Config::new(vec![up])).await;
    let resp = client()
        .post(format!("{base}/api/items?x=1&y=two"))
        .header("x-custom", "kept")
        .header("x-forwarded-for", "203.0.113.7")
        .header("connection", "x-client-hop")
        .header("x-client-hop", "secret")
        .header("x-request-id", "req-42")
        .body("payload")
        .send()
        .await
        .expect("send");
    assert_eq!(resp.status(), StatusCode::OK);
    let h = resp.headers().clone();
    assert_eq!(h["x-upstream"], "a", "end-to-end response header kept");
    assert!(
        !h.contains_key("x-upstream-hop"),
        "hop-by-hop response header removed"
    );
    assert_eq!(
        h["x-request-id"], "req-42",
        "valid incoming request id propagated"
    );
    let v: serde_json::Value = resp.json().await.expect("json");
    assert_eq!(v["method"], "POST");
    assert_eq!(v["uri"], "/api/items?x=1&y=two");
    assert_eq!(v["body"], "payload");
    let sent: &serde_json::Value = &v["headers"];
    assert_eq!(sent["x-custom"], "kept");
    assert_eq!(
        sent["x-forwarded-for"], "203.0.113.7, 127.0.0.1",
        "client IP appended"
    );
    assert_eq!(sent["x-forwarded-proto"], "http");
    assert!(
        sent["x-forwarded-host"]
            .as_str()
            .expect("set")
            .starts_with("127.0.0.1:")
    );
    assert!(
        sent.get("x-client-hop").is_none(),
        "header named in Connection removed"
    );
    assert_eq!(sent["x-request-id"], "req-42");
}

#[tokio::test]
async fn generates_request_id_and_passes_status_through() {
    let app = Router::new().fallback(|| async { (StatusCode::NOT_FOUND, "nope") });
    let (base, _) = proxy(Config::new(vec![serve(app).await])).await;
    let resp = client()
        .get(format!("{base}/missing"))
        .header("x-request-id", "bad id!")
        .send()
        .await
        .expect("send");
    assert_eq!(
        resp.status(),
        StatusCode::NOT_FOUND,
        "upstream status is not rewritten"
    );
    let id = resp.headers()["x-request-id"]
        .to_str()
        .expect("ascii")
        .to_owned();
    assert_ne!(id, "bad id!", "invalid incoming id replaced");
    assert!(id.contains('-'));
}

#[tokio::test]
async fn round_robin_spreads_load() {
    let (a, ha) = echo("a").await;
    let (b, hb) = echo("b").await;
    let (c, hc) = echo("c").await;
    let (base, _) = proxy(Config::new(vec![a, b, c])).await;
    for _ in 0..30 {
        assert!(
            client()
                .get(format!("{base}/"))
                .send()
                .await
                .expect("send")
                .status()
                .is_success()
        );
    }
    let hits = [
        ha.load(Ordering::SeqCst),
        hb.load(Ordering::SeqCst),
        hc.load(Ordering::SeqCst),
    ];
    assert_eq!(hits, [10, 10, 10]);
}

#[tokio::test]
async fn connect_failures_retry_any_method_and_eject_the_dead_upstream() {
    let (live, hits) = echo("live").await;
    let mut cfg = Config::new(vec![dead().await, live]);
    cfg.eject_after = 2;
    cfg.eject_for = Duration::from_secs(60);
    let (base, p) = proxy(cfg).await;
    for i in 0..6 {
        // POST too: a refused connection means the request never reached any upstream.
        let r = client()
            .post(format!("{base}/job/{i}"))
            .body("x")
            .send()
            .await
            .expect("send");
        assert_eq!(
            r.status(),
            StatusCode::OK,
            "request {i} retried on the live upstream"
        );
    }
    assert_eq!(
        hits.load(Ordering::SeqCst),
        6,
        "each request ran exactly once"
    );
    let s = p.status();
    assert!(!s[0].available, "dead upstream ejected");
    assert_eq!(s[0].requests, 2, "after ejection no more attempts go to it");
}

#[tokio::test]
async fn all_upstreams_down_is_502() {
    let (base, p) = proxy(Config::new(vec![dead().await, dead().await])).await;
    let r = client().get(format!("{base}/")).send().await.expect("send");
    assert_eq!(r.status(), StatusCode::BAD_GATEWAY);
    assert!(r.headers().contains_key("x-request-id"));
    assert_eq!(
        p.status().iter().map(|s| s.requests).sum::<u64>(),
        2,
        "each tried once"
    );
}

#[tokio::test]
async fn timeouts_are_504_and_never_retried() {
    let hits = Arc::new(AtomicU64::new(0));
    let h = Arc::clone(&hits);
    let slow = Router::new().fallback(move || {
        h.fetch_add(1, Ordering::SeqCst);
        async {
            tokio::time::sleep(Duration::from_secs(5)).await;
            "late"
        }
    });
    let (fast, fast_hits) = echo("fast").await;
    let mut cfg = Config::new(vec![serve(slow).await, fast]);
    cfg.response_timeout = Duration::from_millis(200);
    let (base, _) = proxy(cfg).await;
    let started = std::time::Instant::now();
    let r = client().get(format!("{base}/")).send().await.expect("send");
    assert_eq!(r.status(), StatusCode::GATEWAY_TIMEOUT);
    assert!(started.elapsed() < Duration::from_secs(3));
    assert_eq!(
        (
            hits.load(Ordering::SeqCst),
            fast_hits.load(Ordering::SeqCst)
        ),
        (1, 0),
        "the request may have run: no retry"
    );
}

#[tokio::test]
async fn body_limit_is_413() {
    let (up, hits) = echo("a").await;
    let mut cfg = Config::new(vec![up]);
    cfg.max_body = 1024;
    let (base, _) = proxy(cfg).await;
    let r = client()
        .post(format!("{base}/"))
        .body(vec![b'x'; 4096])
        .send()
        .await
        .expect("send");
    assert_eq!(r.status(), StatusCode::PAYLOAD_TOO_LARGE);
    // Chunked (no Content-Length) bodies are limited too.
    let chunks =
        futures_util::stream::iter((0..8).map(|_| Ok::<_, std::io::Error>(vec![b'y'; 512])));
    let r = client()
        .post(format!("{base}/"))
        .body(reqwest::Body::wrap_stream(chunks))
        .send()
        .await
        .expect("send");
    assert_eq!(r.status(), StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(hits.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn concurrency_limit_and_streaming() {
    // The upstream sends one chunk, then waits for a signal before finishing the body.
    let release = Arc::new(Notify::new());
    let r = Arc::clone(&release);
    let app = Router::new().fallback(move || {
        let r = Arc::clone(&r);
        async move {
            let stream = futures_util::stream::unfold(0u8, move |state| {
                let r = Arc::clone(&r);
                async move {
                    match state {
                        0 => Some((Ok::<_, std::io::Error>("first-chunk ".to_owned()), 1)),
                        1 => {
                            r.notified().await;
                            Some((Ok("rest".to_owned()), 2))
                        }
                        _ => None,
                    }
                }
            });
            Body::from_stream(stream)
        }
    });
    let mut cfg = Config::new(vec![serve(app).await]);
    cfg.max_concurrency = 1;
    let (base, _) = proxy(cfg).await;
    let mut streaming = client()
        .get(format!("{base}/download"))
        .send()
        .await
        .expect("send");
    // Streaming, not buffering: the first chunk arrives while the upstream is still mid-body.
    let first = tokio::time::timeout(Duration::from_secs(5), streaming.chunk())
        .await
        .expect("first chunk in time")
        .expect("read");
    assert_eq!(first.as_deref(), Some(&b"first-chunk "[..]));
    // The open stream still holds the only permit.
    let busy = client()
        .get(format!("{base}/other"))
        .send()
        .await
        .expect("send");
    assert_eq!(busy.status(), StatusCode::SERVICE_UNAVAILABLE);
    release.notify_one();
    let rest = streaming.chunk().await.expect("read");
    assert_eq!(rest.as_deref(), Some(&b"rest"[..]));
    assert_eq!(streaming.chunk().await.expect("end"), None);
    // Body finished, so the permit was released. The health endpoint is not proxied.
    let mut ok = false;
    for _ in 0..50 {
        if client()
            .get(format!("{base}/_proxy/health"))
            .send()
            .await
            .expect("send")
            .status()
            == StatusCode::OK
        {
            ok = true;
            break;
        }
        tokio::task::yield_now().await;
    }
    assert!(ok);
    let after = client()
        .get(format!("{base}/again"))
        .send()
        .await
        .expect("send");
    assert_ne!(
        after.status(),
        StatusCode::SERVICE_UNAVAILABLE,
        "permit returned after the stream ended"
    );
}
