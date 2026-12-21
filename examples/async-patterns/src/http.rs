//! A deliberately minimal HTTP/1.1 GET client, used to demonstrate
//! **concurrent requests with timeouts and resource limits** without network
//! access or a heavy dependency tree.
//!
//! **Not for production.** It supports only plain-text HTTP, `Connection:
//! close` and bodies delimited by connection close (no chunked encoding, no
//! TLS, no redirects, no keep-alive). Use `reqwest` (or `hyper`) in real code.
//! The concurrency, timeout and limit patterns here carry over unchanged.

use crate::bounded::{JobFailed, run_bounded};
use std::net::SocketAddr;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

/// Responses larger than this are rejected (resource-exhaustion defence).
pub const MAX_RESPONSE_BYTES: u64 = 1 << 20;

/// A parsed response.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Response {
    /// HTTP status code.
    pub status: u16,
    /// Body decoded as UTF-8 (lossy).
    pub body: String,
}

/// Fetch failures.
#[derive(Debug, thiserror::Error)]
pub enum FetchError {
    /// The path must start with `/` and contain no spaces or control characters.
    /// This blocks request-line and header injection (`"/x\r\nHost: evil"`).
    #[error("invalid request path")]
    InvalidPath,
    /// The whole exchange (connect, write and read) exceeded the timeout.
    #[error("request timed out")]
    Timeout,
    /// Network error.
    #[error("I/O error")]
    Io(#[from] std::io::Error),
    /// The server's reply is not parseable HTTP.
    #[error("malformed response")]
    Malformed,
    /// The response exceeded [`MAX_RESPONSE_BYTES`].
    #[error("response exceeds {MAX_RESPONSE_BYTES} bytes")]
    TooLarge,
}

impl FetchError {
    /// Transient errors that are worth retrying (see `retry::retry`).
    #[must_use]
    pub const fn is_retryable(&self) -> bool {
        matches!(self, Self::Timeout | Self::Io(_))
    }
}

// ANCHOR: get
/// `GET path` from `addr`, with one deadline for the entire exchange.
///
/// # Errors
/// See [`FetchError`].
pub async fn get(addr: SocketAddr, path: &str, timeout: Duration) -> Result<Response, FetchError> {
    if !path.starts_with('/') || path.bytes().any(|b| b.is_ascii_control() || b == b' ') {
        return Err(FetchError::InvalidPath);
    }
    // A timeout around the *whole* operation. Per-step timeouts can add up to
    // far more than the caller is willing to wait.
    tokio::time::timeout(timeout, exchange(addr, path))
        .await
        .map_err(|_| FetchError::Timeout)?
}

async fn exchange(addr: SocketAddr, path: &str) -> Result<Response, FetchError> {
    let mut stream = TcpStream::connect(addr).await?;
    let request = format!(
        "GET {path} HTTP/1.1\r\nHost: {addr}\r\nUser-Agent: rust-handbook-example\r\nConnection: close\r\n\r\n"
    );
    stream.write_all(request.as_bytes()).await?;

    let mut raw = Vec::new();
    // Read at most one byte more than allowed: enough to detect "too large"
    // without ever buffering an unbounded body.
    (&mut stream)
        .take(MAX_RESPONSE_BYTES + 1)
        .read_to_end(&mut raw)
        .await?;
    if raw.len() as u64 > MAX_RESPONSE_BYTES {
        return Err(FetchError::TooLarge);
    }
    parse(&raw)
}

fn parse(raw: &[u8]) -> Result<Response, FetchError> {
    let split = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or(FetchError::Malformed)?;
    let head = std::str::from_utf8(&raw[..split]).map_err(|_| FetchError::Malformed)?;
    let status_line = head.lines().next().ok_or(FetchError::Malformed)?;
    let mut parts = status_line.split(' ');
    let (Some(version), Some(code)) = (parts.next(), parts.next()) else {
        return Err(FetchError::Malformed);
    };
    if !version.starts_with("HTTP/1.") {
        return Err(FetchError::Malformed);
    }
    let status = code.parse().map_err(|_| FetchError::Malformed)?;
    Ok(Response {
        status,
        body: String::from_utf8_lossy(&raw[split + 4..]).into_owned(),
    })
}
// ANCHOR_END: get

// ANCHOR: fetch_all
/// Fetches many paths concurrently, with at most `concurrency` connections
/// open at once and a per-request `timeout`. One failure doesn't cancel the
/// others; each result is reported in input order.
pub async fn fetch_all(
    addr: SocketAddr,
    paths: Vec<String>,
    concurrency: usize,
    timeout: Duration,
) -> Vec<Result<Response, JobFailed<FetchError>>> {
    run_bounded(paths, concurrency, move |path| async move {
        get(addr, &path, timeout).await
    })
    .await
}
// ANCHOR_END: fetch_all

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_status_and_body() {
        let r = parse(b"HTTP/1.1 404 Not Found\r\nContent-Length: 3\r\n\r\nnah").unwrap();
        assert_eq!(
            r,
            Response {
                status: 404,
                body: "nah".into()
            }
        );
        assert!(matches!(parse(b"garbage"), Err(FetchError::Malformed)));
        assert!(matches!(
            parse(b"SSH-2.0 x\r\n\r\n"),
            Err(FetchError::Malformed)
        ));
    }
}
