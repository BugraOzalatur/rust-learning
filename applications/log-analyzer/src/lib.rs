//! Access-log analysis.
//!
//! Memory is bounded regardless of input size, except for the distinct-key maps:
//! - latencies go into a fixed log-scale [`Histogram`] (approximate percentiles: a reported value
//!   is the upper bound of its bucket, at most 12.5% above the true sample),
//!   instead of a `Vec` of every sample;
//! - per-path/IP counters can grow with cardinality, so they are capped at [`MAX_KEYS`]; once full,
//!   new keys are counted under `"(other)"`.
//!
//! [`Stats`] values merge associatively ([`Stats::merge`]), so files are analysed in parallel and
//! combined.

pub mod parse;

use serde::Serialize;
use std::collections::HashMap;
use std::io::{self, BufRead};

/// Maximum distinct paths / IPs / agents tracked each.
pub const MAX_KEYS: usize = 10_000;

/// Log-scale histogram of microsecond values: 8 sub-buckets per power of two.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Histogram {
    counts: Vec<u64>,
    total: u64,
}

const SUB: u32 = 8;

impl Default for Histogram {
    fn default() -> Self {
        Self {
            counts: vec![0; (64 * SUB) as usize],
            total: 0,
        }
    }
}

impl Histogram {
    fn bucket(v: u64) -> usize {
        if v < u64::from(SUB) {
            return usize::try_from(v).unwrap_or(0);
        }
        let exp = 63 - v.leading_zeros(); // floor(log2 v), >= 3
        let mantissa = (v >> (exp - 3)) & u64::from(SUB - 1); // next 3 bits below the top bit
        (exp * SUB) as usize + usize::try_from(mantissa).unwrap_or(0) - 16
    }

    /// Upper bound of a bucket (inverse of `bucket`).
    fn upper(b: usize) -> u64 {
        let b = u32::try_from(b).unwrap_or(u32::MAX);
        if b < SUB {
            return u64::from(b);
        }
        let b = b + 16;
        let (exp, mantissa) = (b / SUB, b % SUB);
        let base = (u64::from(SUB) + u64::from(mantissa)) << (exp - 3);
        // Parenthesized so the top bucket yields exactly u64::MAX instead of overflowing.
        base + ((1 << (exp - 3)) - 1)
    }

    /// Records a value.
    pub fn record(&mut self, v: u64) {
        self.counts[Self::bucket(v)] += 1;
        self.total += 1;
    }

    /// Value at quantile `q` (0.0–1.0): the upper bound of the bucket containing it.
    #[must_use]
    pub fn quantile(&self, q: f64) -> Option<u64> {
        if self.total == 0 {
            return None;
        }
        #[expect(
            clippy::cast_precision_loss,
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "rank in 1..=total"
        )]
        let rank = ((q.clamp(0.0, 1.0) * self.total as f64).ceil() as u64).max(1);
        let mut seen = 0;
        self.counts.iter().enumerate().find_map(|(i, c)| {
            seen += c;
            (seen >= rank).then(|| Self::upper(i))
        })
    }

    fn merge(&mut self, other: &Self) {
        self.counts
            .iter_mut()
            .zip(&other.counts)
            .for_each(|(a, b)| *a += b);
        self.total += other.total;
    }
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
struct Counter(HashMap<String, u64>);

impl Counter {
    fn add(&mut self, key: &str, n: u64) {
        if let Some(c) = self.0.get_mut(key) {
            *c += n; // common case: no allocation
        } else if self.0.len() < MAX_KEYS {
            self.0.insert(key.to_owned(), n);
        } else {
            *self.0.entry("(other)".to_owned()).or_default() += n;
        }
    }
    fn top(&self, n: usize) -> Vec<(String, u64)> {
        let mut v: Vec<_> = self.0.iter().map(|(k, c)| (k.clone(), *c)).collect();
        v.sort_unstable_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        v.truncate(n);
        v
    }
    fn merge(&mut self, other: &Self) {
        for (k, c) in &other.0 {
            self.add(k, *c);
        }
    }
}

/// Accumulated statistics.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Stats {
    lines: u64,
    malformed: u64,
    first_malformed: Vec<u64>,
    bytes: u64,
    status: [u64; 6], // index = status / 100
    paths: Counter,
    error_paths: Counter,
    ips: Counter,
    hours: Counter,
    latency: Histogram,
}

/// Serializable summary.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Summary {
    /// Parsed requests.
    pub requests: u64,
    /// Lines that failed to parse.
    pub malformed: u64,
    /// Line numbers of the first few malformed lines (per input).
    pub first_malformed_lines: Vec<u64>,
    /// Total response bytes.
    pub bytes: u64,
    /// Counts of 1xx..5xx.
    pub status_classes: [(String, u64); 5],
    /// Share of 5xx responses.
    pub server_error_rate: f64,
    /// Most requested paths.
    pub top_paths: Vec<(String, u64)>,
    /// Paths with most 4xx/5xx.
    pub top_error_paths: Vec<(String, u64)>,
    /// Busiest clients.
    pub top_ips: Vec<(String, u64)>,
    /// Requests per hour, chronological within the log's own order of hour keys.
    pub busiest_hours: Vec<(String, u64)>,
    /// Latency percentiles in microseconds (approximate), if the log has request times.
    pub latency_p50_p95_p99_us: Option<[u64; 3]>,
}

impl Stats {
    /// Processes one line (1-based `line_no` used for error reporting).
    pub fn feed(&mut self, line: &str, line_no: u64) {
        self.lines += 1;
        let Some(l) = parse::parse(line) else {
            self.malformed += 1;
            if self.first_malformed.len() < 5 {
                self.first_malformed.push(line_no);
            }
            return;
        };
        self.bytes += l.bytes;
        self.status[usize::from(l.status / 100)] += 1;
        self.paths.add(l.path, 1);
        if l.status >= 400 {
            self.error_paths.add(l.path, 1);
        }
        self.ips.add(l.ip, 1);
        self.hours.add(l.hour(), 1);
        if let Some(us) = l.micros {
            self.latency.record(us);
        }
    }

    /// Reads a whole input. Invalid UTF-8 lines count as malformed (lossy decoding).
    ///
    /// # Errors
    /// I/O errors.
    pub fn read(mut reader: impl BufRead) -> io::Result<Self> {
        let mut s = Self::default();
        let mut buf = Vec::new();
        let mut n = 0;
        // Reuse one buffer for every line: no per-line allocation.
        while reader.read_until(b'\n', &mut buf)? > 0 {
            n += 1;
            match std::str::from_utf8(&buf) {
                Ok(line) => s.feed(line.trim_end_matches(['\n', '\r']), n),
                Err(_) => s.feed("", n),
            }
            buf.clear();
        }
        Ok(s)
    }

    /// Combines two partial results.
    #[must_use]
    pub fn merge(mut self, other: &Self) -> Self {
        self.lines += other.lines;
        self.malformed += other.malformed;
        self.first_malformed.extend(
            other
                .first_malformed
                .iter()
                .take(5usize.saturating_sub(self.first_malformed.len())),
        );
        self.bytes += other.bytes;
        self.status
            .iter_mut()
            .zip(other.status)
            .for_each(|(a, b)| *a += b);
        self.paths.merge(&other.paths);
        self.error_paths.merge(&other.error_paths);
        self.ips.merge(&other.ips);
        self.hours.merge(&other.hours);
        self.latency.merge(&other.latency);
        self
    }

    /// Summary with `top` entries per ranking.
    #[must_use]
    pub fn summary(&self, top: usize) -> Summary {
        let requests = self.lines - self.malformed;
        let class = |i: usize| (format!("{i}xx"), self.status[i]);
        #[expect(clippy::cast_precision_loss, reason = "ratio for display")]
        let server_error_rate = if requests == 0 {
            0.0
        } else {
            self.status[5] as f64 / requests as f64
        };
        let latency = self
            .latency
            .quantile(0.5)
            .zip(self.latency.quantile(0.95))
            .zip(self.latency.quantile(0.99))
            .map(|((a, b), c)| [a, b, c]);
        Summary {
            requests,
            malformed: self.malformed,
            first_malformed_lines: self.first_malformed.clone(),
            bytes: self.bytes,
            status_classes: [class(1), class(2), class(3), class(4), class(5)],
            server_error_rate,
            top_paths: self.paths.top(top),
            top_error_paths: self.error_paths.top(top),
            top_ips: self.ips.top(top),
            busiest_hours: self.hours.top(top),
            latency_p50_p95_p99_us: latency,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn histogram_buckets_are_monotonic_and_bounded_error() {
        let mut prev = 0;
        for v in (0..100_000u64).chain([u64::MAX / 2, u64::MAX]) {
            let b = Histogram::bucket(v);
            assert!(b >= prev, "monotonic at {v}");
            prev = b;
            let up = Histogram::upper(b);
            assert!(up >= v, "upper bound {up} < {v}");
            #[expect(clippy::cast_precision_loss, reason = "test")]
            let rel = (up - v) as f64 / v.max(1) as f64;
            assert!(rel <= 0.125, "error {rel} at {v}");
        }
    }

    #[test]
    fn quantiles() {
        let mut h = Histogram::default();
        (1..=1000).for_each(|v| h.record(v));
        let p50 = h.quantile(0.5).unwrap();
        let p99 = h.quantile(0.99).unwrap();
        assert!((500..=563).contains(&p50), "{p50}");
        assert!((990..=1023).contains(&p99), "{p99}");
        assert_eq!(Histogram::default().quantile(0.5), None);
    }

    #[test]
    fn counter_caps_cardinality() {
        let mut c = Counter::default();
        for i in 0..MAX_KEYS + 50 {
            c.add(&format!("/p{i}"), 1);
        }
        assert_eq!(c.0.len(), MAX_KEYS + 1);
        assert_eq!(c.0["(other)"], 50);
    }
}
