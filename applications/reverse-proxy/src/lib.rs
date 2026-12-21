//! An HTTP/1.1 reverse proxy.
//!
//! Request path: concurrency permit → buffer the body (bounded) → strip hop-by-hop headers and
//! add `X-Forwarded-*` → pick an upstream (round robin, skipping ejected ones) → send with a
//! timeout → stream the response back.
//!
//! **Retries.** Only after a *connect* error: the upstream never received a byte of the request,
//! so retrying on another upstream cannot run anything twice, for any method. Errors after the
//! request was sent (timeouts, resets) are never retried: the upstream may have acted on the
//! request, and retrying would also multiply load on a slow backend.
//!
//! **Passive health.** `eject_after` consecutive transport failures eject an upstream for
//! `eject_for`. When it comes back, the failure count is kept, so one more failure ejects it
//! again (half-open) and one success resets it. If *every* upstream is ejected, traffic goes to
//! all of them anyway ("panic mode"): sending to possibly-dead backends beats failing everything.

use axum::Router;
use axum::body::Body;
use axum::extract::{ConnectInfo, Request, State};
use axum::http::header::{self, HeaderMap, HeaderName, HeaderValue};
use axum::http::{Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use futures_util::StreamExt;
use serde::Serialize;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use tokio::sync::Semaphore;
use tokio::time::Instant;

/// Proxy settings.
#[derive(Debug, Clone)]
pub struct Config {
    /// Backend base URLs, e.g. `http://10.0.0.5:8080`.
    pub upstreams: Vec<reqwest::Url>,
    /// TCP connect timeout per attempt.
    pub connect_timeout: Duration,
    /// Time allowed until the upstream's response headers arrive.
    pub response_timeout: Duration,
    /// Maximum gap between response body chunks while streaming.
    pub idle_timeout: Duration,
    /// Largest accepted request body (bodies are buffered so they can be retried).
    pub max_body: usize,
    /// Requests handled at once; more get 503.
    pub max_concurrency: usize,
    /// Consecutive transport failures before ejection.
    pub eject_after: u32,
    /// Ejection length.
    pub eject_for: Duration,
}

impl Config {
    /// Defaults for the given upstreams.
    #[must_use]
    pub fn new(upstreams: Vec<reqwest::Url>) -> Self {
        Self {
            upstreams,
            connect_timeout: Duration::from_secs(2),
            response_timeout: Duration::from_secs(30),
            idle_timeout: Duration::from_secs(30),
            max_body: 1 << 20,
            max_concurrency: 1024,
            eject_after: 3,
            eject_for: Duration::from_secs(10),
        }
    }
}

#[derive(Debug)]
struct Upstream {
    url: reqwest::Url,
    failures: AtomicU32,
    ejected_until: Mutex<Option<Instant>>, // never held across .await
    requests: AtomicU64,
}

impl Upstream {
    fn available(&self, now: Instant) -> bool {
        self.ejected_until
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_none_or(|t| t <= now)
    }
}

/// Health snapshot of one upstream.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct UpstreamStatus {
    /// Base URL.
    pub url: String,
    /// False while ejected.
    pub available: bool,
    /// Consecutive transport failures.
    pub failures: u32,
    /// Attempts sent to it.
    pub requests: u64,
}

/// Shared proxy state.
#[derive(Debug)]
pub struct Proxy {
    cfg: Config,
    client: reqwest::Client,
    upstreams: Vec<Upstream>,
    next: AtomicUsize,
    permits: Arc<Semaphore>,
    request_ids: AtomicU64,
    boot: u64,
}

/// Hop-by-hop headers (RFC 9110 §7.6.1): they describe one connection and must not be forwarded.
const HOP_BY_HOP: [&str; 8] = [
    "connection",
    "keep-alive",
    "proxy-authenticate",
    "proxy-authorization",
    "te",
    "trailer",
    "transfer-encoding",
    "upgrade",
];
const REQUEST_ID: &str = "x-request-id";

fn strip_hop_by_hop(h: &mut HeaderMap) {
    // Headers named in `Connection` are hop-by-hop too.
    let listed: Vec<HeaderName> = h
        .get_all(header::CONNECTION)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(','))
        .filter_map(|n| HeaderName::from_bytes(n.trim().as_bytes()).ok())
        .collect();
    for name in listed.iter().map(HeaderName::as_str).chain(HOP_BY_HOP) {
        h.remove(name);
    }
}

fn valid_request_id(v: &HeaderValue) -> bool {
    let b = v.as_bytes();
    !b.is_empty()
        && b.len() <= 64
        && b.iter()
            .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(c))
}

fn error(status: StatusCode, msg: &'static str, id: &HeaderValue) -> Response {
    let mut r = (status, msg).into_response();
    r.headers_mut().insert(REQUEST_ID, id.clone());
    r
}

enum Attempt {
    Ok(reqwest::Response),
    /// Nothing was sent: safe to try another upstream.
    ConnectFailed,
    TimedOut,
    Failed,
}

impl Proxy {
    /// Builds the proxy.
    ///
    /// # Errors
    /// No upstreams, or the HTTP client can't be built.
    pub fn new(cfg: Config) -> anyhow::Result<Arc<Self>> {
        anyhow::ensure!(
            !cfg.upstreams.is_empty(),
            "at least one upstream is required"
        );
        let client = reqwest::Client::builder()
            .connect_timeout(cfg.connect_timeout)
            .read_timeout(cfg.idle_timeout)
            .redirect(reqwest::redirect::Policy::none()) // pass redirects through to the client
            .no_proxy() // never route backend traffic through HTTP_PROXY from the environment
            .build()?;
        let upstreams = cfg
            .upstreams
            .iter()
            .map(|u| Upstream {
                url: u.clone(),
                failures: AtomicU32::new(0),
                ejected_until: Mutex::new(None),
                requests: AtomicU64::new(0),
            })
            .collect();
        let boot = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        Ok(Arc::new(Self {
            permits: Arc::new(Semaphore::new(cfg.max_concurrency)),
            cfg,
            client,
            upstreams,
            next: AtomicUsize::new(0),
            request_ids: AtomicU64::new(0),
            boot,
        }))
    }

    /// Router: `/_proxy/health` reports upstream state; everything else is proxied.
    pub fn router(self: &Arc<Self>) -> Router {
        Router::new()
            .route("/_proxy/health", get(health))
            .fallback(handle)
            .with_state(Arc::clone(self))
    }

    /// Upstream health snapshot.
    #[must_use]
    pub fn status(&self) -> Vec<UpstreamStatus> {
        let now = Instant::now();
        self.upstreams
            .iter()
            .map(|u| UpstreamStatus {
                url: u.url.to_string(),
                available: u.available(now),
                failures: u.failures.load(Ordering::Relaxed),
                requests: u.requests.load(Ordering::Relaxed),
            })
            .collect()
    }

    fn pick(&self, tried: &[usize]) -> Option<usize> {
        let n = self.upstreams.len();
        let start = self.next.fetch_add(1, Ordering::Relaxed) % n;
        let order = (0..n)
            .map(|i| (start + i) % n)
            .filter(|i| !tried.contains(i));
        let now = Instant::now();
        order
            .clone()
            .find(|&i| self.upstreams[i].available(now))
            .or_else(|| {
                // Panic mode: every remaining upstream is ejected; try them anyway.
                let none_available = self.upstreams.iter().all(|u| !u.available(now));
                if none_available {
                    order.into_iter().next()
                } else {
                    None
                }
            })
    }

    fn record(&self, i: usize, ok: bool) {
        let u = &self.upstreams[i];
        if ok {
            u.failures.store(0, Ordering::Relaxed);
            return;
        }
        let failures = u.failures.fetch_add(1, Ordering::Relaxed) + 1;
        if failures >= self.cfg.eject_after {
            *u.ejected_until
                .lock()
                .unwrap_or_else(PoisonError::into_inner) =
                Some(Instant::now() + self.cfg.eject_for);
        }
    }

    async fn attempt(
        &self,
        i: usize,
        method: &Method,
        path_and_query: &str,
        headers: &HeaderMap,
        body: &axum::body::Bytes,
    ) -> Attempt {
        let u = &self.upstreams[i];
        u.requests.fetch_add(1, Ordering::Relaxed);
        let Ok(url) = u.url.join(path_and_query.trim_start_matches('/')) else {
            return Attempt::Failed;
        };
        let req = self
            .client
            .request(method.clone(), url)
            .headers(headers.clone())
            .body(body.clone());
        match tokio::time::timeout(self.cfg.response_timeout, req.send()).await {
            Err(_) => Attempt::TimedOut,
            Ok(Ok(resp)) => Attempt::Ok(resp),
            Ok(Err(e)) if e.is_connect() => Attempt::ConnectFailed,
            Ok(Err(e)) if e.is_timeout() => Attempt::TimedOut,
            Ok(Err(_)) => Attempt::Failed,
        }
    }
}

async fn health(State(p): State<Arc<Proxy>>) -> axum::Json<Vec<UpstreamStatus>> {
    axum::Json(p.status())
}

async fn handle(
    State(p): State<Arc<Proxy>>,
    ConnectInfo(client): ConnectInfo<SocketAddr>,
    req: Request,
) -> Response {
    let (parts, body) = req.into_parts();
    let id = parts
        .headers
        .get(REQUEST_ID)
        .filter(|v| valid_request_id(v))
        .cloned()
        .unwrap_or_else(|| {
            let n = p.request_ids.fetch_add(1, Ordering::Relaxed);
            HeaderValue::try_from(format!("{:x}-{n:x}", p.boot))
                .expect("hex digits and '-' are valid header bytes")
        });
    // Checked before reading the body, so an overloaded proxy does no further work.
    let Ok(permit) = Arc::clone(&p.permits).try_acquire_owned() else {
        return error(StatusCode::SERVICE_UNAVAILABLE, "proxy overloaded\n", &id);
    };
    let body = match axum::body::to_bytes(body, p.cfg.max_body).await {
        Ok(b) => b,
        Err(e)
            if std::error::Error::source(&e)
                .is_some_and(|src| src.is::<http_body_util::LengthLimitError>()) =>
        {
            return error(
                StatusCode::PAYLOAD_TOO_LARGE,
                "request body too large\n",
                &id,
            );
        }
        Err(_) => {
            return error(
                StatusCode::BAD_REQUEST,
                "could not read request body\n",
                &id,
            );
        }
    };

    let mut headers = parts.headers;
    let original_host = headers.remove(header::HOST);
    strip_hop_by_hop(&mut headers);
    let ip = client.ip().to_string();
    let xff = match headers.get("x-forwarded-for").and_then(|v| v.to_str().ok()) {
        Some(prev) => format!("{prev}, {ip}"),
        None => ip,
    };
    if let Ok(v) = HeaderValue::try_from(xff) {
        headers.insert("x-forwarded-for", v);
    }
    headers.insert("x-forwarded-proto", HeaderValue::from_static("http"));
    if let Some(h) = original_host {
        headers.insert("x-forwarded-host", h);
    }
    headers.insert(REQUEST_ID, id.clone());
    let path_and_query = parts.uri.path_and_query().map_or("/", |pq| pq.as_str());

    let mut tried = Vec::new();
    let max_attempts = p.upstreams.len().min(3);
    while tried.len() < max_attempts {
        let Some(i) = p.pick(&tried) else { break };
        tried.push(i);
        match p
            .attempt(i, &parts.method, path_and_query, &headers, &body)
            .await
        {
            Attempt::Ok(resp) => {
                p.record(i, true);
                let mut out = Response::builder().status(resp.status());
                let mut h = resp.headers().clone();
                strip_hop_by_hop(&mut h);
                h.insert(REQUEST_ID, id.clone());
                if let Some(hm) = out.headers_mut() {
                    *hm = h;
                }
                // The permit lives as long as the body stream, so streaming responses count
                // against the concurrency limit until they finish.
                let stream = resp.bytes_stream().map(move |chunk| {
                    let _held = &permit;
                    chunk
                });
                return out.body(Body::from_stream(stream)).unwrap_or_else(|_| {
                    error(StatusCode::BAD_GATEWAY, "invalid upstream response\n", &id)
                });
            }
            Attempt::ConnectFailed => p.record(i, false), // nothing sent: try the next upstream
            Attempt::TimedOut => {
                p.record(i, false);
                return error(StatusCode::GATEWAY_TIMEOUT, "upstream timed out\n", &id);
            }
            Attempt::Failed => {
                p.record(i, false);
                return error(StatusCode::BAD_GATEWAY, "upstream error\n", &id);
            }
        }
    }
    error(StatusCode::BAD_GATEWAY, "no upstream reachable\n", &id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hop_by_hop_and_connection_listed_headers_are_removed() {
        let mut h = HeaderMap::new();
        h.insert(
            "connection",
            HeaderValue::from_static("keep-alive, X-Secret-Hop"),
        );
        h.insert("keep-alive", HeaderValue::from_static("timeout=5"));
        h.insert("x-secret-hop", HeaderValue::from_static("1"));
        h.insert("transfer-encoding", HeaderValue::from_static("chunked"));
        h.insert("x-end-to-end", HeaderValue::from_static("kept"));
        strip_hop_by_hop(&mut h);
        assert_eq!(h.len(), 1);
        assert!(h.contains_key("x-end-to-end"));
    }

    #[test]
    fn request_ids_are_validated() {
        assert!(valid_request_id(&HeaderValue::from_static("abc-123_x.y")));
        assert!(!valid_request_id(&HeaderValue::from_static("has space")));
        assert!(!valid_request_id(&HeaderValue::from_static("")));
        assert!(!valid_request_id(
            &HeaderValue::try_from("a".repeat(65)).unwrap()
        ));
    }
}
