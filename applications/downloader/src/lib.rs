//! Concurrent HTTP downloader.
//!
//! Each download streams to `<name>.part`, then is `fsync`ed and renamed to `<name>`. A finished
//! file is therefore always complete, and an interrupted one is never mistaken for complete.
//! On retry, an existing `.part` is resumed with `Range: bytes=N-` when the server answers
//! `206 Partial Content`; a `200` means "no range support" and the download restarts.

use futures_util::StreamExt;
use reqwest::{StatusCode, header};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use thiserror::Error;
use tokio::io::AsyncWriteExt;

/// Settings.
#[derive(Debug, Clone)]
pub struct Options {
    /// Downloads in parallel.
    pub concurrency: usize,
    /// Largest accepted file.
    pub max_bytes: u64,
    /// Attempts per file (resuming where possible).
    pub attempts: u32,
    /// Fail if no data arrives for this long (a stalled connection), checked per chunk.
    pub idle_timeout: Duration,
    /// Connection timeout.
    pub connect_timeout: Duration,
    /// Backoff before attempt n+1 is `backoff · 2^(n-1)`.
    pub backoff: Duration,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            concurrency: 4,
            max_bytes: 1 << 30,
            attempts: 4,
            idle_timeout: Duration::from_secs(30),
            connect_timeout: Duration::from_secs(10),
            backoff: Duration::from_millis(500),
        }
    }
}

/// Why a download failed.
#[derive(Debug, Error)]
pub enum DownloadError {
    /// URL unusable.
    #[error("invalid URL: {0}")]
    BadUrl(String),
    /// Non-retryable HTTP status.
    #[error("HTTP {0}")]
    Status(StatusCode),
    /// Larger than [`Options::max_bytes`].
    #[error("file exceeds the {0}-byte limit")]
    TooLarge(u64),
    /// Retries exhausted.
    #[error("failed after {attempts} attempts: {last}")]
    Exhausted {
        /// Attempts made.
        attempts: u32,
        /// Last error.
        last: String,
    },
    /// Local file system.
    #[error("file system: {0}")]
    Io(#[from] std::io::Error),
}

/// Result of one URL.
#[derive(Debug)]
pub struct Outcome {
    /// Requested URL.
    pub url: String,
    /// Final path and size, or the error.
    pub result: Result<(PathBuf, u64), DownloadError>,
}

/// Safe local file name from a URL path: last segment, only `[A-Za-z0-9._-]`, no leading dot,
/// at most 100 bytes; `download` if nothing usable remains. Never contains a path separator, so a
/// URL like `/../../etc/passwd` cannot escape the output directory.
#[must_use]
pub fn file_name(url: &reqwest::Url) -> String {
    let last = url
        .path_segments()
        .and_then(|mut s| s.next_back())
        .unwrap_or("");
    let decoded = percent_decode(last);
    let mut name: String = decoded
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || "._-".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect();
    name = name.trim_start_matches('.').to_owned();
    name.truncate(100);
    if name.is_empty() || name.chars().all(|c| c == '_') {
        "download".to_owned()
    } else {
        name
    }
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && let Some(v) = s
                .get(i + 1..i + 3)
                .and_then(|h| u8::from_str_radix(h, 16).ok())
        {
            out.push(v);
            i += 3;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Picks unique names: `a.txt`, `a-1.txt`, `a-2.txt`, ...
fn unique(name: String, taken: &mut HashSet<String>, dir: &Path) -> String {
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s.to_owned(), format!(".{e}")),
        _ => (name.clone(), String::new()),
    };
    let mut candidate = name;
    let mut n = 1;
    while taken.contains(&candidate) || dir.join(&candidate).exists() {
        candidate = format!("{stem}-{n}{ext}");
        n += 1;
    }
    taken.insert(candidate.clone());
    candidate
}

enum Attempt {
    Done(u64),
    Retry(String),
    Fail(DownloadError),
}

async fn attempt(
    http: &reqwest::Client,
    url: &reqwest::Url,
    part: &Path,
    opts: &Options,
    progress: &AtomicU64,
) -> Attempt {
    let have = tokio::fs::metadata(part).await.map_or(0, |m| m.len());
    let mut req = http.get(url.clone());
    if have > 0 {
        req = req.header(header::RANGE, format!("bytes={have}-"));
    }
    let mut resp = match tokio::time::timeout(opts.idle_timeout, req.send()).await {
        Err(_) => return Attempt::Retry("timed out waiting for response".into()),
        Ok(Err(e)) => return Attempt::Retry(format!("request failed: {e}")),
        Ok(Ok(r)) => r,
    };
    let status = resp.status();
    let resume = match status {
        StatusCode::PARTIAL_CONTENT if have > 0 => true,
        StatusCode::OK => false, // full body: (re)start from zero
        StatusCode::RANGE_NOT_SATISFIABLE => {
            // Our partial file is unusable (e.g. the remote file shrank): start over next attempt.
            let _ = tokio::fs::remove_file(part).await; // may not exist; next attempt starts clean either way
            return Attempt::Retry("range not satisfiable; restarting".into());
        }
        s if s.is_server_error() || s == StatusCode::TOO_MANY_REQUESTS => {
            return Attempt::Retry(format!("HTTP {s}"));
        }
        s => return Attempt::Fail(DownloadError::Status(s)),
    };
    let start = if resume { have } else { 0 };
    if let Some(len) = resp.content_length()
        && start + len > opts.max_bytes
    {
        return Attempt::Fail(DownloadError::TooLarge(opts.max_bytes));
    }
    let file = if resume {
        tokio::fs::OpenOptions::new().append(true).open(part).await
    } else {
        tokio::fs::File::create(part).await
    };
    let mut file = match file {
        Ok(f) => tokio::io::BufWriter::new(f),
        Err(e) => return Attempt::Fail(e.into()),
    };
    let mut written = start;
    loop {
        let chunk = match tokio::time::timeout(opts.idle_timeout, resp.chunk()).await {
            Err(_) => {
                return flush_then(
                    file,
                    Attempt::Retry("stalled: no data within idle timeout".into()),
                )
                .await;
            }
            Ok(Err(e)) => {
                return flush_then(file, Attempt::Retry(format!("connection broke: {e}"))).await;
            }
            Ok(Ok(None)) => break,
            Ok(Ok(Some(c))) => c,
        };
        written += chunk.len() as u64;
        if written > opts.max_bytes {
            // Without Content-Length the limit can only be enforced while streaming.
            drop(file);
            let _ = tokio::fs::remove_file(part).await; // discard the oversized partial; error irrelevant
            return Attempt::Fail(DownloadError::TooLarge(opts.max_bytes));
        }
        if let Err(e) = file.write_all(&chunk).await {
            return Attempt::Fail(e.into());
        }
        progress.fetch_add(chunk.len() as u64, Ordering::Relaxed);
    }
    if let Err(e) = async {
        file.flush().await?;
        file.get_ref().sync_all().await
    }
    .await
    {
        return Attempt::Fail(e.into());
    }
    Attempt::Done(written)
}

/// Keeps what was received so far (so the next attempt can resume), then returns `then`.
async fn flush_then(mut file: tokio::io::BufWriter<tokio::fs::File>, then: Attempt) -> Attempt {
    match file.flush().await {
        Ok(()) => then,
        Err(e) => Attempt::Fail(e.into()),
    }
}

async fn download_one(
    http: reqwest::Client,
    url: reqwest::Url,
    dest: PathBuf,
    opts: Arc<Options>,
    progress: Arc<AtomicU64>,
) -> Result<(PathBuf, u64), DownloadError> {
    let part = dest.with_extension(match dest.extension() {
        Some(e) => format!("{}.part", e.to_string_lossy()),
        None => "part".to_owned(),
    });
    let mut last = String::new();
    for n in 1..=opts.attempts.max(1) {
        match attempt(&http, &url, &part, &opts, &progress).await {
            Attempt::Done(bytes) => {
                tokio::fs::rename(&part, &dest).await?;
                return Ok((dest, bytes));
            }
            Attempt::Fail(e) => return Err(e),
            Attempt::Retry(why) => {
                last = why;
                if n < opts.attempts {
                    tokio::time::sleep(opts.backoff.saturating_mul(1 << (n - 1).min(10))).await;
                }
            }
        }
    }
    Err(DownloadError::Exhausted {
        attempts: opts.attempts,
        last,
    })
}

/// Downloads every URL into `dir`, at most `opts.concurrency` at a time. Results are in input
/// order. `progress` counts received bytes (for a progress display).
///
/// # Errors
/// Only for an unusable output directory or client setup; per-URL failures are in the outcomes.
pub async fn download_all(
    urls: &[String],
    dir: &Path,
    opts: Options,
    progress: Arc<AtomicU64>,
) -> Result<Vec<Outcome>, DownloadError> {
    tokio::fs::create_dir_all(dir).await?;
    let http = reqwest::Client::builder()
        .user_agent(concat!("downloader/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(opts.connect_timeout)
        .build()
        .map_err(|e| DownloadError::BadUrl(e.to_string()))?;
    let opts = Arc::new(opts);
    let mut taken = HashSet::new();
    let jobs: Vec<_> = urls
        .iter()
        .map(|u| match reqwest::Url::parse(u) {
            Ok(url) if matches!(url.scheme(), "http" | "https") => {
                let dest = dir.join(unique(file_name(&url), &mut taken, dir));
                Ok((url, dest))
            }
            Ok(_) => Err(DownloadError::BadUrl(format!(
                "{u}: only http and https are supported"
            ))),
            Err(e) => Err(DownloadError::BadUrl(format!("{u}: {e}"))),
        })
        .collect();
    let concurrency = opts.concurrency.max(1);
    let results: Vec<Result<(PathBuf, u64), DownloadError>> = futures_util::stream::iter(jobs)
        .map(|job| {
            let (http, opts, progress) = (http.clone(), Arc::clone(&opts), Arc::clone(&progress));
            async move {
                let (url, dest) = job?;
                download_one(http, url, dest, opts, progress).await
            }
        })
        // `buffered` (not `buffer_unordered`): bounded concurrency, results in input order.
        .buffered(concurrency)
        .collect()
        .await;
    Ok(urls
        .iter()
        .cloned()
        .zip(results)
        .map(|(url, result)| Outcome { url, result })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name(u: &str) -> String {
        file_name(&reqwest::Url::parse(u).unwrap())
    }

    #[test]
    fn file_names_are_safe() {
        assert_eq!(name("https://x.org/files/report.pdf?sig=1"), "report.pdf");
        assert_eq!(
            name("https://x.org/a/..%2F..%2Fetc%2Fpasswd"),
            "_.._etc_passwd"
        );
        assert_eq!(
            name("https://x.org/../../etc/passwd"),
            "passwd",
            "URL parser already normalizes dot segments"
        );
        assert_eq!(name("https://x.org/.hidden"), "hidden");
        assert_eq!(name("https://x.org/"), "download");
        assert_eq!(name("https://x.org/%E2%82%AC price.txt"), "__price.txt");
        assert_eq!(
            name(&format!("https://x.org/{}", "a".repeat(300))).len(),
            100
        );
    }

    #[test]
    fn unique_names() {
        let dir = std::env::temp_dir().join("downloader-unique-test-does-not-exist");
        let mut taken = HashSet::new();
        assert_eq!(unique("a.txt".into(), &mut taken, &dir), "a.txt");
        assert_eq!(unique("a.txt".into(), &mut taken, &dir), "a-1.txt");
        assert_eq!(unique("README".into(), &mut taken, &dir), "README");
        assert_eq!(unique("README".into(), &mut taken, &dir), "README-1");
    }
}
