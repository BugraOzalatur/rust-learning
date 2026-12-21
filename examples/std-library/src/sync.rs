//! `std::sync`, `std::thread` and `std::time`: one-time initialization, sharing, channels.

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, LazyLock, Mutex, OnceLock, RwLock};
use std::thread;
use std::time::{Duration, Instant};

// ANCHOR: lazy
/// A table built on first use, shared by all threads, without `lazy_static!` or `once_cell`
/// (`LazyLock` is stable since Rust 1.80).
static HTTP_REASONS: LazyLock<HashMap<u16, &'static str>> = LazyLock::new(|| {
    HashMap::from([
        (200, "OK"),
        (404, "Not Found"),
        (503, "Service Unavailable"),
    ])
});

/// Looks up a reason phrase.
#[must_use]
pub fn reason(code: u16) -> Option<&'static str> {
    HTTP_REASONS.get(&code).copied()
}

/// A value initialized at runtime from arguments, exactly once (`OnceLock`, stable since 1.70).
static INSTANCE_NAME: OnceLock<String> = OnceLock::new();

/// Sets the instance name; returns `false` if it was already set.
pub fn set_instance_name(name: &str) -> bool {
    INSTANCE_NAME.set(name.to_owned()).is_ok()
}

/// The instance name, if set.
#[must_use]
pub fn instance_name() -> Option<&'static str> {
    INSTANCE_NAME.get().map(String::as_str)
}
// ANCHOR_END: lazy

// ANCHOR: shared
/// Read-mostly configuration behind an `RwLock`, a counter as an atomic, a list behind a
/// `Mutex`: the right primitive for each access pattern.
#[derive(Debug, Default)]
pub struct Stats {
    pub(crate) requests: AtomicUsize,
    pub(crate) errors: Mutex<Vec<String>>,
    pub(crate) limit: RwLock<usize>,
}

/// Runs `threads` workers that each handle `per_thread` requests against shared stats.
#[must_use]
pub fn run_workers(threads: usize, per_thread: usize) -> (usize, usize) {
    let stats = Arc::new(Stats {
        limit: RwLock::new(per_thread / 2),
        ..Stats::default()
    });
    let handles: Vec<_> = (0..threads)
        .map(|t| {
            let stats = Arc::clone(&stats);
            thread::spawn(move || {
                for i in 0..per_thread {
                    stats.requests.fetch_add(1, Ordering::Relaxed);
                    // Hold the read guard only as long as needed.
                    let over = i >= *stats.limit.read().unwrap_or_else(|e| e.into_inner());
                    if over {
                        stats
                            .errors
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .push(format!("t{t}#{i}"));
                    }
                }
            })
        })
        .collect();
    for h in handles {
        // A worker panic is a bug; surface it instead of hiding it.
        h.join().expect("worker panicked");
    }
    let errors = stats.errors.lock().unwrap_or_else(|e| e.into_inner()).len();
    (stats.requests.load(Ordering::Relaxed), errors)
}
// ANCHOR_END: shared

// ANCHOR: channel
/// Fan-in with a bounded channel: producers block when the consumer falls behind
/// (backpressure). The loop ends when every sender has been dropped.
#[must_use]
pub fn fan_in(producers: usize, items: usize, capacity: usize) -> usize {
    let (tx, rx) = mpsc::sync_channel::<usize>(capacity);
    thread::scope(|s| {
        for p in 0..producers {
            let tx = tx.clone();
            s.spawn(move || {
                for i in 0..items {
                    if tx.send(p * items + i).is_err() {
                        return; // receiver gone: stop producing
                    }
                }
            });
        }
        drop(tx); // otherwise the receiver waits forever for this last sender
        rx.iter().count()
    })
}
// ANCHOR_END: channel

// ANCHOR: time
/// Measures elapsed time with `Instant` (monotonic). `SystemTime` is wall-clock time and can jump
/// backwards (NTP, manual changes): use it for timestamps, never for durations.
#[must_use]
pub fn time_it<T>(f: impl FnOnce() -> T) -> (T, Duration) {
    let start = Instant::now();
    let out = f();
    (out, start.elapsed())
}
// ANCHOR_END: time

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sync_primitives() {
        assert_eq!(reason(404), Some("Not Found"));
        assert_eq!(reason(418), None);
        assert!(set_instance_name("api-1"));
        assert!(!set_instance_name("api-2"), "OnceLock is set once");
        assert_eq!(instance_name(), Some("api-1"));

        assert_eq!(run_workers(4, 100), (400, 200));
        assert_eq!(fan_in(4, 1000, 8), 4000);
        let (v, d) = time_it(|| (1..=1000u64).sum::<u64>());
        assert_eq!(v, 500_500);
        assert!(d < Duration::from_secs(5));
    }
}
