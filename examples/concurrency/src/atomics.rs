//! Atomics and memory ordering.
//!
//! Under `--cfg loom` the atomics come from `loom`, so the Loom model checker
//! can explore every allowed interleaving and memory-ordering outcome (see
//! `tests/loom.rs`). The code is otherwise identical.

#[cfg(loom)]
use loom::sync::atomic::{AtomicBool, AtomicU64, Ordering};
#[cfg(not(loom))]
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

// ANCHOR: counter
/// A statistics counter. `Relaxed` is enough: every increment is atomic, and
/// no *other* memory is published through this value, so no ordering is needed.
#[derive(Debug, Default)]
pub struct HitCounter(AtomicU64);

impl HitCounter {
    /// Increments; returns the previous value.
    pub fn hit(&self) -> u64 {
        self.0.fetch_add(1, Ordering::Relaxed)
    }
    /// Current value. With concurrent writers this is a snapshot that may already be stale.
    pub fn get(&self) -> u64 {
        self.0.load(Ordering::Relaxed)
    }
}
// ANCHOR_END: counter

// ANCHOR: publish
/// One-shot publication of a value from a writer thread to reader threads.
///
/// The `Release` store on `ready` and the `Acquire` load that observes it
/// form a *happens-before* edge: everything the writer did before the
/// release (here, storing `data`) is visible to a reader after the acquire.
/// This is the pattern underneath `OnceLock`, mutex unlock/lock and channels.
#[derive(Debug, Default)]
pub struct Mailbox {
    data: AtomicU64,
    ready: AtomicBool,
}

impl Mailbox {
    /// Creates an empty mailbox.
    #[cfg(not(loom))]
    #[must_use]
    pub const fn new() -> Self {
        Self {
            data: AtomicU64::new(0),
            ready: AtomicBool::new(false),
        }
    }

    /// Creates an empty mailbox (loom atomics have no `const fn new`).
    #[cfg(loom)]
    #[must_use]
    pub fn new() -> Self {
        Self {
            data: AtomicU64::new(0),
            ready: AtomicBool::new(false),
        }
    }

    /// Publishes `value`. Call at most once.
    pub fn publish(&self, value: u64) {
        self.data.store(value, Ordering::Relaxed);
        self.ready.store(true, Ordering::Release); // "everything above is done"
    }

    /// Returns the value once it has been published.
    pub fn try_read(&self) -> Option<u64> {
        if self.ready.load(Ordering::Acquire) {
            // Synchronized with the Release store, so `data` is guaranteed to be the published value.
            Some(self.data.load(Ordering::Relaxed))
        } else {
            None
        }
    }

    /// **Deliberately wrong** variant using `Relaxed` for the flag, kept for the
    /// Loom test that proves it broken: a reader may see `ready == true` and
    /// still read the old `data` (0). On x86-64 this rarely shows up in
    /// practice, because the hardware orders stores strongly. On ARM (such as
    /// Apple Silicon) it can. Either way it is a bug, because the language
    /// memory model allows it.
    pub fn try_read_relaxed_bug(&self) -> Option<u64> {
        if self.ready.load(Ordering::Relaxed) {
            Some(self.data.load(Ordering::Relaxed))
        } else {
            None
        }
    }

    /// Writer half of the broken protocol.
    pub fn publish_relaxed_bug(&self, value: u64) {
        self.data.store(value, Ordering::Relaxed);
        self.ready.store(true, Ordering::Relaxed);
    }
}
// ANCHOR_END: publish

// ANCHOR: cas
/// Records the maximum observed latency with a compare-and-swap loop.
/// (`AtomicU64::fetch_max` does the same in one call; the explicit loop shows
/// the general pattern for read-modify-write operations std doesn't provide.)
#[derive(Debug, Default)]
pub struct MaxGauge(AtomicU64);

impl MaxGauge {
    /// Raises the gauge to `sample` if it is larger.
    pub fn observe(&self, sample: u64) {
        let mut current = self.0.load(Ordering::Relaxed);
        while sample > current {
            match self.0.compare_exchange_weak(
                current,
                sample,
                Ordering::Relaxed,
                Ordering::Relaxed,
            ) {
                Ok(_) => return,
                Err(actual) => current = actual, // another thread changed it; retry with the fresh value
            }
        }
    }

    /// Current maximum.
    pub fn get(&self) -> u64 {
        self.0.load(Ordering::Relaxed)
    }
}
// ANCHOR_END: cas

#[cfg(all(test, not(loom)))]
mod tests {
    use super::*;
    use std::thread;

    #[test]
    fn counter_is_exact_under_contention() {
        let c = HitCounter::default(); // scoped threads borrow it: no Arc needed
        thread::scope(|s| {
            for _ in 0..8 {
                s.spawn(|| {
                    for _ in 0..10_000 {
                        c.hit();
                    }
                });
            }
        });
        assert_eq!(c.get(), 80_000);
    }

    #[test]
    fn mailbox_publishes_once() {
        let m = Mailbox::new();
        assert_eq!(m.try_read(), None);
        m.publish(42);
        assert_eq!(m.try_read(), Some(42));
    }

    #[test]
    fn max_gauge_keeps_the_maximum() {
        let g = MaxGauge::default();
        thread::scope(|s| {
            for t in 0..4u64 {
                let g = &g;
                s.spawn(move || (0..1000).for_each(|i| g.observe(i * 4 + t)));
            }
        });
        assert_eq!(g.get(), 3999);
    }
}
