//! Integration tests against an in-process HTTP server (real sockets on 127.0.0.1).

use async_patterns::bounded::JobFailed;
use async_patterns::http::{FetchError, fetch_all, get};
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

struct Server {
    addr: SocketAddr,
    peak: Arc<AtomicUsize>,
}

/// Routes: `/echo/<text>`, `/delay/<ms>`, `/big` (2 MiB), anything else → 404.
async fn start_server() -> Server {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind an ephemeral port");
    let addr = listener.local_addr().expect("bound socket has an address");
    let in_flight = Arc::new(AtomicUsize::new(0));
    let peak = Arc::new(AtomicUsize::new(0));
    let (f, p) = (Arc::clone(&in_flight), Arc::clone(&peak));
    tokio::spawn(async move {
        loop {
            let Ok((mut sock, _)) = listener.accept().await else {
                return;
            };
            let (f, p) = (Arc::clone(&f), Arc::clone(&p));
            tokio::spawn(async move {
                let now = f.fetch_add(1, Ordering::SeqCst) + 1;
                p.fetch_max(now, Ordering::SeqCst);
                let mut buf = vec![0u8; 8192];
                let mut len = 0;
                while !buf[..len].windows(4).any(|w| w == b"\r\n\r\n") && len < buf.len() {
                    match sock.read(&mut buf[len..]).await {
                        Ok(0) | Err(_) => break,
                        Ok(n) => len += n,
                    }
                }
                let req = String::from_utf8_lossy(&buf[..len]);
                let path = req.split(' ').nth(1).unwrap_or("/").to_owned();
                let (status, body) = if let Some(text) = path.strip_prefix("/echo/") {
                    ("200 OK", text.to_owned())
                } else if let Some(ms) = path.strip_prefix("/delay/") {
                    tokio::time::sleep(Duration::from_millis(ms.parse().unwrap_or(0))).await;
                    ("200 OK", "slow".to_owned())
                } else if path == "/big" {
                    ("200 OK", "x".repeat(2 << 20))
                } else {
                    ("404 Not Found", String::new())
                };
                let resp = format!(
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = sock.write_all(resp.as_bytes()).await;
                f.fetch_sub(1, Ordering::SeqCst);
            });
        }
    });
    Server { addr, peak }
}

const T: Duration = Duration::from_secs(5);

#[tokio::test]
async fn simple_get_and_status_codes() {
    let s = start_server().await;
    let r = get(s.addr, "/echo/hello", T).await.unwrap();
    assert_eq!((r.status, r.body.as_str()), (200, "hello"));
    assert_eq!(get(s.addr, "/nope", T).await.unwrap().status, 404);
}

#[tokio::test]
async fn timeout_covers_the_whole_exchange() {
    let s = start_server().await;
    let err = get(s.addr, "/delay/2000", Duration::from_millis(100))
        .await
        .unwrap_err();
    assert!(matches!(err, FetchError::Timeout));
    assert!(err.is_retryable());
}

#[tokio::test]
async fn oversized_responses_are_rejected() {
    let s = start_server().await;
    assert!(matches!(
        get(s.addr, "/big", T).await,
        Err(FetchError::TooLarge)
    ));
}

#[tokio::test]
async fn header_injection_is_rejected_before_connecting() {
    let s = start_server().await;
    for bad in ["/x\r\nHost: evil", "no-slash", "/a b"] {
        assert!(
            matches!(get(s.addr, bad, T).await, Err(FetchError::InvalidPath)),
            "{bad:?}"
        );
    }
}

#[tokio::test]
async fn concurrent_fetch_respects_the_connection_limit() {
    let s = start_server().await;
    let paths: Vec<String> = (0..12).map(|i| format!("/delay/{}", 30 + i)).collect();
    let started = std::time::Instant::now();
    let results = fetch_all(s.addr, paths, 4, T).await;
    assert!(
        results
            .iter()
            .all(|r| matches!(r, Ok(resp) if resp.body == "slow"))
    );
    let peak = s.peak.load(Ordering::SeqCst);
    assert!(peak <= 4, "peak concurrency {peak} exceeded the limit");
    assert!(peak >= 2, "requests did not overlap (peak {peak})");
    // Sequential would take >= 12 × 30 ms = 360 ms; 3 waves of 4 take ~120 ms.
    assert!(
        started.elapsed() < Duration::from_millis(350),
        "{:?}",
        started.elapsed()
    );
}

#[tokio::test]
async fn failures_are_reported_per_request() {
    let s = start_server().await;
    let paths = vec!["/echo/a".into(), "/delay/1000".into(), "/echo/c".into()];
    let results = fetch_all(s.addr, paths, 3, Duration::from_millis(200)).await;
    assert!(matches!(&results[0], Ok(r) if r.body == "a"));
    assert!(matches!(
        &results[1],
        Err(JobFailed::Job(FetchError::Timeout))
    ));
    assert!(matches!(&results[2], Ok(r) if r.body == "c"));
}
