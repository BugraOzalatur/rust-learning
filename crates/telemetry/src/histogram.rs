//! A lock-free latency histogram with Prometheus text exposition.

use std::fmt::Write as _;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

// ANCHOR: histogram
/// Fixed upper bounds (seconds), one counter per bucket, plus sum and count.
///
/// `observe` is two or three relaxed atomic adds: safe from any number of threads, no lock, no
/// allocation. Counters are independent, so a concurrent `render` can see a sum that is slightly
/// ahead of or behind the counts; Prometheus tolerates that, and every update is eventually
/// visible. Bucket counts are stored non-cumulatively and summed when rendering.
#[derive(Debug)]
pub struct Histogram {
    bounds: Box<[f64]>,
    buckets: Box<[AtomicU64]>, // one per bound, plus +Inf
    sum_micros: AtomicU64,
    count: AtomicU64,
}

impl Histogram {
    /// `bounds` in seconds, strictly increasing and finite.
    ///
    /// # Panics
    /// If `bounds` is empty, unsorted or not finite: a programming error, caught at startup.
    #[must_use]
    pub fn new(bounds: &[f64]) -> Self {
        assert!(!bounds.is_empty(), "at least one bucket bound");
        assert!(
            bounds.iter().all(|b| b.is_finite()) && bounds.windows(2).all(|w| w[0] < w[1]),
            "bounds must be finite and strictly increasing"
        );
        Self {
            bounds: bounds.into(),
            buckets: (0..=bounds.len()).map(|_| AtomicU64::new(0)).collect(),
            sum_micros: AtomicU64::new(0),
            count: AtomicU64::new(0),
        }
    }

    /// Records one observation.
    pub fn observe(&self, d: Duration) {
        let secs = d.as_secs_f64();
        let i = self.bounds.partition_point(|&b| b < secs); // first bound >= secs
        self.buckets[i].fetch_add(1, Ordering::Relaxed);
        let micros = u64::try_from(d.as_micros()).unwrap_or(u64::MAX);
        self.sum_micros.fetch_add(micros, Ordering::Relaxed);
        self.count.fetch_add(1, Ordering::Relaxed);
    }

    /// Number of observations.
    #[must_use]
    pub fn count(&self) -> u64 {
        self.count.load(Ordering::Relaxed)
    }

    /// Appends the Prometheus text format for metric `name` (with `_bucket`, `_sum`, `_count`).
    pub fn render(&self, name: &str, help: &str, out: &mut String) {
        // Writing to a String cannot fail.
        let _ = writeln!(out, "# HELP {name} {help}\n# TYPE {name} histogram");
        let mut cumulative = 0;
        for (i, bound) in self.bounds.iter().enumerate() {
            cumulative += self.buckets[i].load(Ordering::Relaxed);
            let _ = writeln!(out, "{name}_bucket{{le=\"{bound}\"}} {cumulative}");
        }
        cumulative += self.buckets[self.bounds.len()].load(Ordering::Relaxed);
        let sum = self.sum_micros.load(Ordering::Relaxed) as f64 / 1e6;
        let _ = writeln!(out, "{name}_bucket{{le=\"+Inf\"}} {cumulative}");
        let _ = writeln!(out, "{name}_sum {sum}\n{name}_count {cumulative}");
    }
}
// ANCHOR_END: histogram

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bucket_boundaries_are_inclusive_and_rendering_is_cumulative() {
        let h = Histogram::new(&[0.01, 0.1, 1.0]);
        for ms in [5, 10, 50, 100, 2000] {
            h.observe(Duration::from_millis(ms));
        }
        let mut out = String::new();
        h.render(
            "http_request_duration_seconds",
            "Request latency.",
            &mut out,
        );
        assert_eq!(
            out,
            "# HELP http_request_duration_seconds Request latency.\n\
             # TYPE http_request_duration_seconds histogram\n\
             http_request_duration_seconds_bucket{le=\"0.01\"} 2\n\
             http_request_duration_seconds_bucket{le=\"0.1\"} 4\n\
             http_request_duration_seconds_bucket{le=\"1\"} 4\n\
             http_request_duration_seconds_bucket{le=\"+Inf\"} 5\n\
             http_request_duration_seconds_sum 2.165\n\
             http_request_duration_seconds_count 5\n"
        );
    }

    #[test]
    fn concurrent_observations_are_all_counted() {
        let h = Histogram::new(&[0.001, 0.01]);
        std::thread::scope(|s| {
            for t in 0..8u64 {
                let h = &h;
                s.spawn(move || {
                    for i in 0..10_000u64 {
                        h.observe(Duration::from_micros((t * 10_000 + i) % 20_000));
                    }
                });
            }
        });
        assert_eq!(h.count(), 80_000);
        let mut out = String::new();
        h.render("x", "x", &mut out);
        // Even threads observe 0..9999 µs, odd ones 10 000..19 999: 4 threads × 1001 values ≤ 1 ms.
        assert!(out.contains("x_bucket{le=\"0.001\"} 4004\n"), "{out}");
        assert!(out.contains("x_bucket{le=\"+Inf\"} 80000\n"));
    }

    #[test]
    #[should_panic(expected = "strictly increasing")]
    fn unsorted_bounds_are_rejected() {
        let _ = Histogram::new(&[1.0, 0.5]);
    }
}
