//! Worker counters in the Prometheus text format (no client library needed for counters).

use std::fmt::Write as _;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

/// Upper bounds (seconds) of the job duration histogram.
const BUCKETS: [f64; 12] = [
    0.005, 0.01, 0.025, 0.05, 0.1, 0.25, 0.5, 1.0, 2.5, 10.0, 60.0, 300.0,
];

macro_rules! counters {
    ($($name:ident: $help:literal),* $(,)?) => {
        /// Monotonic counters plus a duration histogram for one worker process.
        #[derive(Debug, Default)]
        pub struct WorkerMetrics {
            $(#[doc = $help] pub $name: AtomicU64,)*
            /// Jobs currently executing.
            pub in_flight: AtomicU64,
            buckets: [AtomicU64; BUCKETS.len()],
            duration_count: AtomicU64,
            duration_micros: AtomicU64,
        }
        impl WorkerMetrics {
            /// Prometheus exposition text.
            #[must_use]
            pub fn render(&self) -> String {
                let mut out = String::new();
                $(
                    let _ = writeln!(out, "# HELP jobs_worker_{}_total {}", stringify!($name), $help);
                    let _ = writeln!(out, "# TYPE jobs_worker_{}_total counter", stringify!($name));
                    let _ = writeln!(out, "jobs_worker_{}_total {}", stringify!($name), self.$name.load(Ordering::Relaxed));
                )*
                self.render_rest(&mut out);
                out
            }
        }
    };
}

counters! {
    claimed: "Jobs claimed.",
    succeeded: "Jobs that succeeded.",
    retried: "Failed attempts scheduled for another try.",
    dead: "Jobs moved to the dead letters by this worker.",
    cancelled: "Jobs cancelled while running.",
    released: "Jobs given back at shutdown.",
    timeouts: "Attempts that exceeded the job timeout.",
    panics: "Attempts whose handler panicked.",
    lease_lost: "Jobs this worker stopped because it no longer held the lease.",
    fenced_writes: "Result writes rejected because another worker owns the job now.",
    reaped: "Expired leases (any worker's) this worker's reaper took back.",
    db_errors: "Database errors in the worker loops.",
}

impl WorkerMetrics {
    /// Adds one job duration to the histogram.
    pub fn observe(&self, d: Duration) {
        let s = d.as_secs_f64();
        for (b, bound) in self.buckets.iter().zip(BUCKETS) {
            if s <= bound {
                b.fetch_add(1, Ordering::Relaxed);
            }
        }
        self.duration_count.fetch_add(1, Ordering::Relaxed);
        let micros = u64::try_from(d.as_micros()).unwrap_or(u64::MAX);
        self.duration_micros.fetch_add(micros, Ordering::Relaxed);
    }

    fn render_rest(&self, out: &mut String) {
        // `write!` into a String cannot fail.
        let _ = writeln!(
            out,
            "# HELP jobs_worker_in_flight Jobs currently executing."
        );
        let _ = writeln!(out, "# TYPE jobs_worker_in_flight gauge");
        let _ = writeln!(
            out,
            "jobs_worker_in_flight {}",
            self.in_flight.load(Ordering::Relaxed)
        );
        let _ = writeln!(
            out,
            "# HELP jobs_worker_job_duration_seconds Handler run time per attempt."
        );
        let _ = writeln!(out, "# TYPE jobs_worker_job_duration_seconds histogram");
        for (b, bound) in self.buckets.iter().zip(BUCKETS) {
            let _ = writeln!(
                out,
                "jobs_worker_job_duration_seconds_bucket{{le=\"{bound}\"}} {}",
                b.load(Ordering::Relaxed)
            );
        }
        let count = self.duration_count.load(Ordering::Relaxed);
        #[expect(
            clippy::cast_precision_loss,
            reason = "a float sum is what the exposition format wants"
        )]
        let sum = self.duration_micros.load(Ordering::Relaxed) as f64 / 1e6;
        let _ = writeln!(
            out,
            "jobs_worker_job_duration_seconds_bucket{{le=\"+Inf\"}} {count}"
        );
        let _ = writeln!(out, "jobs_worker_job_duration_seconds_sum {sum}");
        let _ = writeln!(out, "jobs_worker_job_duration_seconds_count {count}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn histogram_is_cumulative_and_text_is_well_formed() {
        let m = WorkerMetrics::default();
        m.observe(Duration::from_millis(3));
        m.observe(Duration::from_millis(70));
        m.observe(Duration::from_secs(1000));
        m.claimed.fetch_add(3, Ordering::Relaxed);
        let t = m.render();
        assert!(t.contains("jobs_worker_claimed_total 3\n"));
        assert!(t.contains("jobs_worker_job_duration_seconds_bucket{le=\"0.005\"} 1\n"));
        assert!(t.contains("jobs_worker_job_duration_seconds_bucket{le=\"0.1\"} 2\n"));
        assert!(t.contains("jobs_worker_job_duration_seconds_bucket{le=\"300\"} 2\n"));
        assert!(t.contains("jobs_worker_job_duration_seconds_bucket{le=\"+Inf\"} 3\n"));
        for line in t.lines().filter(|l| !l.starts_with('#')) {
            let (_, value) = line.rsplit_once(' ').expect("name value");
            assert!(value.parse::<f64>().is_ok(), "{line}");
        }
    }
}
