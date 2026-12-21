//! Real-time metrics: StatsD-style ingest, sharded aggregation, Prometheus export.
//!
//! Line format (one per line, many per UDP datagram):
//! `name:value|type[|@rate][|#tag:value,tag2:value2]`, where type is `c` (counter), `g`
//! (gauge), `ms` or `h` (timing/histogram). A counter with `@0.1` was sampled 1 in 10, so it
//! counts as `value / 0.1`.
//!
//! Export semantics (Prometheus): counters are cumulative since start; gauges are the last value;
//! histograms become `summary` series: quantiles over the **last flush window**, plus cumulative
//! `_sum` and `_count`.

pub mod histogram;
pub mod server;

use histogram::Histogram;
use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;
use std::hash::{BuildHasher, RandomState};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use thiserror::Error;

/// Metric kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Monotonic count.
    Counter,
    /// Last value wins.
    Gauge,
    /// Distribution.
    Histogram,
}

/// A parsed line, borrowing from the input.
#[derive(Debug, Clone, PartialEq)]
pub struct Sample<'a> {
    /// Metric name as sent.
    pub name: &'a str,
    /// Value (already scaled by the sample rate for counters).
    pub value: f64,
    /// Kind.
    pub kind: Kind,
    /// Tags, as sent.
    pub tags: Vec<(&'a str, &'a str)>,
}

/// Why a line was rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum ParseError {
    /// Structure is wrong.
    #[error("malformed line")]
    Malformed,
    /// Not a finite number, or negative where that's meaningless.
    #[error("invalid value")]
    Value,
    /// Unknown type code.
    #[error("unknown metric type")]
    Type,
    /// Rate not in (0, 1].
    #[error("invalid sample rate")]
    Rate,
    /// Name or tag too long, or too many tags.
    #[error("limits exceeded")]
    Limits,
}

const MAX_NAME: usize = 200;
const MAX_TAGS: usize = 16;

/// Parses one line.
///
/// # Errors
/// [`ParseError`].
pub fn parse_line(line: &str) -> Result<Sample<'_>, ParseError> {
    let (name, rest) = line
        .trim_end_matches('\r')
        .split_once(':')
        .ok_or(ParseError::Malformed)?;
    if name.is_empty() || name.len() > MAX_NAME {
        return Err(if name.is_empty() {
            ParseError::Malformed
        } else {
            ParseError::Limits
        });
    }
    let mut parts = rest.split('|');
    let value: f64 = parts
        .next()
        .ok_or(ParseError::Malformed)?
        .parse()
        .map_err(|_| ParseError::Value)?;
    if !value.is_finite() {
        return Err(ParseError::Value);
    }
    let kind = match parts.next() {
        Some("c") => Kind::Counter,
        Some("g") => Kind::Gauge,
        Some("ms" | "h") => Kind::Histogram,
        Some(_) => return Err(ParseError::Type),
        None => return Err(ParseError::Malformed),
    };
    if kind != Kind::Gauge && value < 0.0 {
        return Err(ParseError::Value); // negative counts and durations are bugs upstream
    }
    let mut rate = 1.0;
    let mut tags = Vec::new();
    for p in parts {
        if let Some(r) = p.strip_prefix('@') {
            rate = r.parse().map_err(|_| ParseError::Rate)?;
            if !(rate > 0.0 && rate <= 1.0) {
                return Err(ParseError::Rate);
            }
        } else if let Some(t) = p.strip_prefix('#') {
            for kv in t.split(',').filter(|s| !s.is_empty()) {
                let (k, v) = kv.split_once(':').unwrap_or((kv, ""));
                if k.is_empty() || k.len() > 100 || v.len() > 200 {
                    return Err(ParseError::Limits);
                }
                tags.push((k, v));
            }
            if tags.len() > MAX_TAGS {
                return Err(ParseError::Limits);
            }
        } else {
            return Err(ParseError::Malformed);
        }
    }
    let value = if kind == Kind::Counter {
        value / rate
    } else {
        value
    };
    Ok(Sample {
        name,
        value,
        kind,
        tags,
    })
}

/// Prometheus-safe name: `[a-zA-Z_:][a-zA-Z0-9_:]*`; other characters become `_`.
#[must_use]
pub fn metric_name(raw: &str) -> String {
    let mut s: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == ':' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if s.starts_with(|c: char| c.is_ascii_digit()) {
        s.insert(0, '_');
    }
    s
}

fn label_name(raw: &str) -> String {
    let mut s: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if s.starts_with(|c: char| c.is_ascii_digit()) || s.starts_with("__") {
        s.insert(0, 'x'); // `__` prefix is reserved by Prometheus
    }
    s
}

/// Escapes a label value for the text exposition format.
#[must_use]
pub fn escape_label_value(v: &str) -> String {
    let mut out = String::with_capacity(v.len());
    for c in v.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            c => out.push(c),
        }
    }
    out
}

/// Canonical label set: sanitized names, sorted, escaped values. Later duplicates win.
fn labels(tags: &[(&str, &str)]) -> String {
    let sorted: BTreeMap<String, &str> = tags.iter().map(|(k, v)| (label_name(k), *v)).collect();
    sorted
        .iter()
        .map(|(k, v)| format!("{k}=\"{}\"", escape_label_value(v)))
        .collect::<Vec<_>>()
        .join(",")
}

#[derive(Debug)]
enum Series {
    Counter(f64),
    Gauge(f64),
    Histogram {
        window: Histogram,
        count: u64,
        sum: f64,
    },
}

/// Why a valid sample was not aggregated.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum Rejected {
    /// Series limit reached; new series are dropped (existing ones keep updating).
    #[error("too many series")]
    Cardinality,
    /// The name was already used with a different kind.
    #[error("kind conflict")]
    KindConflict,
}

/// One shard's state. Keyed by `(name, labels)`; `kinds` keeps a name's kind consistent.
#[derive(Debug, Default)]
pub struct Aggregator {
    series: HashMap<(String, String), Series>,
    kinds: HashMap<String, Kind>,
    max_series: usize,
}

impl Aggregator {
    /// Holds at most `max_series` series.
    #[must_use]
    pub fn new(max_series: usize) -> Self {
        Self {
            max_series,
            ..Self::default()
        }
    }

    /// Adds a sample.
    ///
    /// # Errors
    /// [`Rejected`].
    pub fn add(&mut self, s: &Sample<'_>) -> Result<(), Rejected> {
        let name = metric_name(s.name);
        match self.kinds.get(&name) {
            Some(k) if *k != s.kind => return Err(Rejected::KindConflict),
            _ => {}
        }
        let key = (name, labels(&s.tags));
        if !self.series.contains_key(&key) {
            if self.series.len() >= self.max_series {
                return Err(Rejected::Cardinality);
            }
            self.kinds.insert(key.0.clone(), s.kind);
            let new = match s.kind {
                Kind::Counter => Series::Counter(0.0),
                Kind::Gauge => Series::Gauge(0.0),
                Kind::Histogram => Series::Histogram {
                    window: Histogram::default(),
                    count: 0,
                    sum: 0.0,
                },
            };
            self.series.insert(key.clone(), new);
        }
        match self.series.get_mut(&key).expect("inserted above") {
            Series::Counter(t) => *t += s.value,
            Series::Gauge(g) => *g = s.value,
            Series::Histogram { window, count, sum } => {
                window.record(s.value);
                *count += 1;
                *sum += s.value;
            }
        }
        Ok(())
    }

    /// Number of series.
    #[must_use]
    pub fn len(&self) -> usize {
        self.series.len()
    }

    /// True if empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.series.is_empty()
    }

    /// Renders all series into `out` (grouped by name, sorted) and resets histogram windows.
    pub fn flush_into(&mut self, out: &mut BTreeMap<String, (Kind, Vec<String>)>) {
        for ((name, labels), s) in &mut self.series {
            let with = |extra: &str| match (labels.is_empty(), extra.is_empty()) {
                (true, true) => String::new(),
                (true, false) => format!("{{{extra}}}"),
                (false, true) => format!("{{{labels}}}"),
                (false, false) => format!("{{{labels},{extra}}}"),
            };
            let (kind, lines) = out
                .entry(name.clone())
                .or_insert_with(|| (Kind::Counter, Vec::new()));
            match s {
                Series::Counter(t) => {
                    *kind = Kind::Counter;
                    lines.push(format!("{name}{} {t}", with("")));
                }
                Series::Gauge(g) => {
                    *kind = Kind::Gauge;
                    lines.push(format!("{name}{} {g}", with("")));
                }
                Series::Histogram { window, count, sum } => {
                    *kind = Kind::Histogram;
                    for q in [0.5, 0.9, 0.99] {
                        if let Some(v) = window.quantile(q) {
                            lines.push(format!("{name}{} {v}", with(&format!("quantile=\"{q}\""))));
                        }
                    }
                    lines.push(format!("{name}_sum{} {sum}", with("")));
                    lines.push(format!("{name}_count{} {count}", with("")));
                    *window = Histogram::default();
                }
            }
        }
    }
}

/// Ingest counters.
#[derive(Debug, Default)]
pub struct IngestStats {
    /// Datagrams received.
    pub packets: AtomicU64,
    /// Lines aggregated.
    pub lines: AtomicU64,
    /// Lines that failed to parse.
    pub parse_errors: AtomicU64,
    /// Samples dropped by the series limit.
    pub cardinality_rejected: AtomicU64,
    /// Samples dropped by a kind conflict.
    pub kind_conflicts: AtomicU64,
}

/// Sharded aggregator: a sample locks only its shard (chosen by metric name, so all series of a
/// name live in one shard and kinds stay consistent).
#[derive(Debug)]
pub struct Collector {
    shards: Box<[Mutex<Aggregator>]>,
    hasher: RandomState,
    /// Counters.
    pub stats: IngestStats,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Collector {
    /// `shards` locks; at most `max_series` series in total.
    #[must_use]
    pub fn new(shards: usize, max_series: usize) -> Self {
        let n = shards.max(1);
        let per = max_series.div_ceil(n).max(1);
        Self {
            shards: (0..n).map(|_| Mutex::new(Aggregator::new(per))).collect(),
            hasher: RandomState::new(),
            stats: IngestStats::default(),
        }
    }

    /// Parses and aggregates every line of a datagram.
    pub fn ingest(&self, datagram: &str) {
        self.stats.packets.fetch_add(1, Ordering::Relaxed);
        for line in datagram.split('\n').filter(|l| !l.trim().is_empty()) {
            match parse_line(line) {
                Ok(s) => {
                    #[expect(
                        clippy::cast_possible_truncation,
                        reason = "only used modulo the shard count"
                    )]
                    let i = self.hasher.hash_one(metric_name(s.name)) as usize % self.shards.len();
                    match lock(&self.shards[i]).add(&s) {
                        Ok(()) => self.stats.lines.fetch_add(1, Ordering::Relaxed),
                        Err(Rejected::Cardinality) => self
                            .stats
                            .cardinality_rejected
                            .fetch_add(1, Ordering::Relaxed),
                        Err(Rejected::KindConflict) => {
                            self.stats.kind_conflicts.fetch_add(1, Ordering::Relaxed)
                        }
                    };
                }
                Err(_) => {
                    self.stats.parse_errors.fetch_add(1, Ordering::Relaxed);
                }
            }
        }
    }

    /// Renders the Prometheus text exposition and starts a new histogram window.
    #[must_use]
    pub fn flush(&self) -> String {
        let mut grouped = BTreeMap::new();
        for s in &self.shards {
            lock(s).flush_into(&mut grouped);
        }
        let mut out = String::new();
        for (name, (kind, mut lines)) in grouped {
            let t = match kind {
                Kind::Counter => "counter",
                Kind::Gauge => "gauge",
                Kind::Histogram => "summary",
            };
            lines.sort();
            let _ = writeln!(out, "# TYPE {name} {t}"); // writing to a String can't fail
            for l in lines {
                let _ = writeln!(out, "{l}");
            }
        }
        let g = |c: &AtomicU64| c.load(Ordering::Relaxed);
        let st = &self.stats;
        let _ = write!(
            out,
            "# TYPE collector_packets counter\ncollector_packets {}\n# TYPE collector_lines counter\ncollector_lines {}\n\
             # TYPE collector_dropped counter\ncollector_dropped{{reason=\"parse\"}} {}\ncollector_dropped{{reason=\"cardinality\"}} {}\ncollector_dropped{{reason=\"kind_conflict\"}} {}\n\
             # TYPE collector_series gauge\ncollector_series {}\n",
            g(&st.packets),
            g(&st.lines),
            g(&st.parse_errors),
            g(&st.cardinality_rejected),
            g(&st.kind_conflicts),
            self.shards.iter().map(|s| lock(s).len()).sum::<usize>()
        );
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parsing() {
        let s = parse_line("api.requests:3|c|@0.5|#route:/users,method:GET").unwrap();
        assert_eq!(
            (s.name, s.value, s.kind),
            ("api.requests", 6.0, Kind::Counter)
        );
        assert_eq!(s.tags, [("route", "/users"), ("method", "GET")]);
        assert_eq!(
            parse_line("temp:-3.5|g").unwrap().value,
            -3.5,
            "negative gauges are fine"
        );
        assert_eq!(parse_line("lat:12.5|ms").unwrap().kind, Kind::Histogram);
        for (line, err) in [
            ("novalue", ParseError::Malformed),
            (":1|c", ParseError::Malformed),
            ("x:abc|c", ParseError::Value),
            ("x:NaN|g", ParseError::Value),
            ("x:inf|ms", ParseError::Value),
            ("x:-1|c", ParseError::Value),
            ("x:1|q", ParseError::Type),
            ("x:1", ParseError::Malformed),
            ("x:1|c|@0", ParseError::Rate),
            ("x:1|c|@1.5", ParseError::Rate),
            ("x:1|c|junk", ParseError::Malformed),
        ] {
            assert_eq!(parse_line(line), Err(err), "{line}");
        }
        let many_tags = format!(
            "x:1|c|#{}",
            (0..17)
                .map(|i| format!("t{i}:v"))
                .collect::<Vec<_>>()
                .join(",")
        );
        assert_eq!(parse_line(&many_tags), Err(ParseError::Limits));
    }

    #[test]
    fn exposition_format_is_exact() {
        let c = Collector::new(4, 100);
        c.ingest(
            "api.requests:1|c|#route:/a\napi.requests:2|c|#route:/a\napi.requests:5|c|#route:/b\n",
        );
        c.ingest("queue.depth:7|g\nqueue.depth:3|g\n");
        c.ingest("bad line\nweird:1|c|#msg:say \"hi\"\\now,9lbl:x\n");
        let out = c.flush();
        let expected = "# TYPE api_requests counter\n\
                        api_requests{route=\"/a\"} 3\n\
                        api_requests{route=\"/b\"} 5\n\
                        # TYPE queue_depth gauge\n\
                        queue_depth 3\n\
                        # TYPE weird counter\n\
                        weird{msg=\"say \\\"hi\\\"\\\\now\",x9lbl=\"x\"} 1\n";
        assert!(out.starts_with(expected), "got:\n{out}");
        assert!(out.contains("collector_dropped{reason=\"parse\"} 1\n"));
        assert!(out.contains("collector_lines 6\n"));
    }

    #[test]
    fn histogram_windows_reset_but_totals_accumulate() {
        let c = Collector::new(1, 100);
        for v in 1..=100 {
            c.ingest(&format!("lat:{v}|ms"));
        }
        let first = c.flush();
        assert!(first.contains("lat_count 100\n") && first.contains("lat_sum 5050\n"));
        assert!(first.contains("lat{quantile=\"0.99\"} "), "{first}");
        c.ingest("lat:1000|ms");
        let second = c.flush();
        assert!(
            second.contains("lat{quantile=\"0.5\"} 1000\n"),
            "new window only has 1000:\n{second}"
        );
        assert!(second.contains("lat_count 101\n"), "count is cumulative");
    }

    #[test]
    fn cardinality_and_kind_conflicts_are_rejected() {
        let c = Collector::new(1, 3);
        for i in 0..10 {
            c.ingest(&format!("hits:1|c|#user:{i}")); // a classic cardinality bomb: user ids as tags
        }
        c.ingest("hits:1|g"); // same name, different kind
        c.ingest("hits:1|c|#user:0"); // existing series still updates
        let out = c.flush();
        assert!(out.contains("hits{user=\"0\"} 2\n"));
        assert!(out.contains("collector_dropped{reason=\"cardinality\"} 7\n"));
        assert!(out.contains("collector_dropped{reason=\"kind_conflict\"} 1\n"));
        assert!(out.contains("collector_series 3\n"));
    }

    #[test]
    fn names_are_sanitized() {
        assert_eq!(metric_name("api.v2/latency-ms"), "api_v2_latency_ms");
        assert_eq!(metric_name("9lives"), "_9lives");
        assert_eq!(label_name("__name__"), "x__name__");
    }
}
