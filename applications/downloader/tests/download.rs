//! Downloads from an in-process server: ranges, mid-stream failures, size limits, stalls,
//! concurrency, and path traversal.
use axum::Router;
use axum::body::{Body, Bytes};
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use downloader::{DownloadError, Options, download_all};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::time::Duration;

const SIZE: usize = 100_000;

fn content() -> Vec<u8> {
    (0..SIZE).map(|i| (i % 251) as u8).collect()
}

#[derive(Default)]
struct Srv {
    break_once: AtomicU32, // /flaky: send half then abort, this many times
    active: AtomicU32,
    peak: AtomicU32,
    ranged_requests: AtomicU32,
}

struct Active(Arc<Srv>);
impl Drop for Active {
    fn drop(&mut self) {
        self.0.active.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Decrements if positive (explicit CAS loop: `fetch_update` is deprecated on new toolchains and
/// `try_update` is newer than the MSRV).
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

async fn file(State(s): State<Arc<Srv>>, Path(name): Path<String>, headers: HeaderMap) -> Response {
    let now = s.active.fetch_add(1, Ordering::SeqCst) + 1;
    s.peak.fetch_max(now, Ordering::SeqCst);
    let guard = Active(Arc::clone(&s));
    tokio::time::sleep(Duration::from_millis(30)).await; // overlap concurrent requests
    let data = content();
    let start = headers
        .get(header::RANGE)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("bytes="))
        .and_then(|v| v.strip_suffix('-'))
        .and_then(|v| v.parse::<usize>().ok());
    let (status, body_bytes) = match start {
        Some(n) if n < data.len() => {
            s.ranged_requests.fetch_add(1, Ordering::SeqCst);
            (StatusCode::PARTIAL_CONTENT, data[n..].to_vec())
        }
        Some(_) => return (StatusCode::RANGE_NOT_SATISFIABLE, "").into_response(),
        None => (StatusCode::OK, data),
    };
    if name == "flaky.bin" && take(&s.break_once) {
        let half = Bytes::from(body_bytes[..body_bytes.len() / 2].to_vec());
        // Pause before failing so the first half actually reaches the client (hyper would
        // otherwise abort before flushing it), like a connection dropping mid-transfer.
        let stream = futures_util::stream::once(async move { Ok::<_, std::io::Error>(half) })
            .chain(futures_util::stream::once(async {
                tokio::time::sleep(Duration::from_millis(100)).await;
                Err(std::io::Error::other("injected disconnect"))
            }));
        drop(guard);
        return (status, Body::from_stream(stream)).into_response();
    }
    if name == "stall.bin" {
        let first = Bytes::from(body_bytes[..10].to_vec());
        let stream = futures_util::stream::once(async move { Ok::<_, std::io::Error>(first) })
            .chain(futures_util::stream::once(async {
                tokio::time::sleep(Duration::from_secs(30)).await;
                Ok(Bytes::new())
            }));
        drop(guard);
        return (status, Body::from_stream(stream)).into_response();
    }
    if name == "chunked-big.bin" {
        // No Content-Length: the limit must be enforced while streaming.
        let chunks = (0..20).map(|_| Ok::<_, std::io::Error>(Bytes::from(vec![0u8; 10_000])));
        drop(guard);
        return (
            status,
            Body::from_stream(futures_util::stream::iter(chunks)),
        )
            .into_response();
    }
    drop(guard);
    let mut h = HeaderMap::new();
    h.insert(header::ACCEPT_RANGES, "bytes".parse().expect("valid"));
    match name.as_str() {
        "missing.bin" => StatusCode::NOT_FOUND.into_response(),
        _ => (status, h, body_bytes).into_response(),
    }
}

use futures_util::StreamExt;

async fn server() -> (String, Arc<Srv>) {
    let s = Arc::new(Srv::default());
    let app = Router::new()
        .route("/f/{name}", get(file))
        .with_state(Arc::clone(&s));
    let l = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let addr = l.local_addr().expect("addr");
    tokio::spawn(async move { axum::serve(l, app).await });
    (format!("http://{addr}/f"), s)
}

fn opts() -> Options {
    Options {
        concurrency: 3,
        attempts: 3,
        backoff: Duration::from_millis(10),
        idle_timeout: Duration::from_millis(500),
        ..Options::default()
    }
}

#[tokio::test]
async fn parallel_downloads_are_bounded_complete_and_ordered() {
    let (base, srv) = server().await;
    let dir = tempfile::tempdir().unwrap();
    let urls: Vec<String> = (0..8)
        .map(|i| format!("{base}/file{i}.bin"))
        .chain([format!("{base}/file0.bin")])
        .collect();
    let progress = Arc::new(AtomicU64::new(0));
    let out = download_all(&urls, dir.path(), opts(), Arc::clone(&progress))
        .await
        .unwrap();
    assert_eq!(out.len(), 9);
    for o in &out {
        let (path, bytes) = o.result.as_ref().unwrap();
        assert_eq!(*bytes, SIZE as u64);
        assert_eq!(std::fs::read(path).unwrap(), content());
    }
    assert!(out[0].result.as_ref().unwrap().0.ends_with("file0.bin"));
    assert!(
        out[8].result.as_ref().unwrap().0.ends_with("file0-1.bin"),
        "duplicate name disambiguated"
    );
    assert_eq!(
        srv.peak.load(Ordering::SeqCst),
        3,
        "concurrency limit reached, not exceeded"
    );
    assert_eq!(progress.load(Ordering::Relaxed), 9 * SIZE as u64);
    assert!(
        std::fs::read_dir(dir.path()).unwrap().all(|e| !e
            .unwrap()
            .file_name()
            .to_string_lossy()
            .ends_with(".part"))
    );
}

#[tokio::test]
async fn resumes_after_mid_stream_failure() {
    let (base, srv) = server().await;
    srv.break_once.store(1, Ordering::SeqCst);
    let dir = tempfile::tempdir().unwrap();
    let out = download_all(
        &[format!("{base}/flaky.bin")],
        dir.path(),
        opts(),
        Arc::default(),
    )
    .await
    .unwrap();
    let (path, bytes) = out[0].result.as_ref().unwrap();
    assert_eq!(*bytes, SIZE as u64);
    assert_eq!(
        std::fs::read(path).unwrap(),
        content(),
        "resumed bytes line up exactly"
    );
    assert_eq!(
        srv.ranged_requests.load(Ordering::SeqCst),
        1,
        "second attempt used a Range request"
    );
}

#[tokio::test]
async fn limits_errors_and_stalls() {
    let (base, _) = server().await;
    let dir = tempfile::tempdir().unwrap();
    let small = Options {
        max_bytes: 50_000,
        ..opts()
    };
    let urls = [
        format!("{base}/big.bin"),
        format!("{base}/chunked-big.bin"),
        format!("{base}/missing.bin"),
        format!("{base}/stall.bin"),
        "ftp://x/y".to_owned(),
        "nonsense".to_owned(),
    ];
    let out = download_all(&urls, dir.path(), small, Arc::default())
        .await
        .unwrap();
    assert!(
        matches!(out[0].result, Err(DownloadError::TooLarge(50_000))),
        "Content-Length precheck"
    );
    assert!(
        matches!(out[1].result, Err(DownloadError::TooLarge(50_000))),
        "streaming check"
    );
    assert!(
        matches!(out[2].result, Err(DownloadError::Status(s)) if s == 404),
        "404 not retried"
    );
    match &out[3].result {
        Err(DownloadError::Exhausted { attempts: 3, last }) => {
            assert!(last.contains("stalled"), "{last}");
        }
        other => panic!("{other:?}"),
    }
    assert!(matches!(out[4].result, Err(DownloadError::BadUrl(_))));
    assert!(matches!(out[5].result, Err(DownloadError::BadUrl(_))));
    let leftovers: Vec<_> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert!(
        !leftovers
            .iter()
            .any(|n| n == "big.bin" || n == "chunked-big.bin"),
        "{leftovers:?}"
    );
}

#[tokio::test]
async fn traversal_stays_inside_output_dir() {
    let (base, _) = server().await;
    let dir = tempfile::tempdir().unwrap();
    let out = download_all(
        &[format!("{base}/..%2F..%2Fescape.bin")],
        dir.path(),
        opts(),
        Arc::default(),
    )
    .await
    .unwrap();
    // The server sees an unknown name and serves content; what matters is where it lands.
    if let Ok((path, _)) = &out[0].result {
        assert_eq!(path.parent(), Some(dir.path()));
        assert!(!path.file_name().unwrap().to_string_lossy().contains('/'));
    }
}
