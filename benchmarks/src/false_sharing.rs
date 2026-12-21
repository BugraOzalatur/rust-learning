//! False sharing: two threads updating *different* variables that sit on the
//! *same* cache line still contend, because cache coherence works per line.

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::thread;

// ANCHOR: false_sharing
/// Two counters, adjacent in memory (16 bytes total: same cache line).
#[derive(Debug, Default)]
pub struct Adjacent {
    /// Written by thread A.
    pub a: AtomicU64,
    /// Written by thread B.
    pub b: AtomicU64,
}

/// A counter padded to its own 128-byte block. 128 bytes covers Apple
/// M-series cache lines (128 B) and adjacent-line prefetching on x86
/// (2 × 64 B), which is also what `crossbeam_utils::CachePadded` uses on
/// those targets.
#[derive(Debug, Default)]
#[repr(align(128))]
pub struct Padded(pub AtomicU64);

/// A counter padded to 64 bytes: enough on x86, *not* enough on 128-byte-line CPUs.
#[derive(Debug, Default)]
#[repr(align(64))]
pub struct Padded64(pub AtomicU64);

/// Two counters 64 bytes apart.
#[derive(Debug, Default)]
pub struct Separate64 {
    /// Written by thread A.
    pub a: Padded64,
    /// Written by thread B.
    pub b: Padded64,
}

/// Same work with 64-byte spacing.
pub fn run_separate64(c: &Separate64, iters: u64) -> (u64, u64) {
    thread::scope(|s| {
        s.spawn(|| (0..iters).for_each(|_| _ = c.a.0.fetch_add(1, Relaxed)));
        s.spawn(|| (0..iters).for_each(|_| _ = c.b.0.fetch_add(1, Relaxed)));
    });
    (c.a.0.load(Relaxed), c.b.0.load(Relaxed))
}

/// Two counters on separate cache lines.
#[derive(Debug, Default)]
pub struct Separate {
    /// Written by thread A.
    pub a: Padded,
    /// Written by thread B.
    pub b: Padded,
}

/// Each of two threads performs `iters` increments on its own counter.
pub fn run_adjacent(c: &Adjacent, iters: u64) -> (u64, u64) {
    thread::scope(|s| {
        s.spawn(|| (0..iters).for_each(|_| _ = c.a.fetch_add(1, Relaxed)));
        s.spawn(|| (0..iters).for_each(|_| _ = c.b.fetch_add(1, Relaxed)));
    });
    (c.a.load(Relaxed), c.b.load(Relaxed))
}

/// Same work, but the counters are on separate cache lines.
pub fn run_separate(c: &Separate, iters: u64) -> (u64, u64) {
    thread::scope(|s| {
        s.spawn(|| (0..iters).for_each(|_| _ = c.a.0.fetch_add(1, Relaxed)));
        s.spawn(|| (0..iters).for_each(|_| _ = c.b.0.fetch_add(1, Relaxed)));
    });
    (c.a.0.load(Relaxed), c.b.0.load(Relaxed))
}
// ANCHOR_END: false_sharing

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::{align_of, offset_of, size_of};

    #[test]
    fn layouts_are_what_the_experiment_assumes() {
        // `repr(align)` is a guarantee. For `Adjacent` (align 8, size 16) only the size is
        // asserted: its two fields share a cache line unless the struct happens to straddle a
        // line boundary, which the measured slowdown shows did not happen in the benchmark.
        assert_eq!(size_of::<Adjacent>(), 16);
        assert_eq!(align_of::<Padded>(), 128);
        assert_eq!(size_of::<Separate>(), 256);
        assert_eq!(offset_of!(Separate, b) - offset_of!(Separate, a), 128);
    }

    #[test]
    fn both_variants_count_correctly() {
        assert_eq!(run_adjacent(&Adjacent::default(), 10_000), (10_000, 10_000));
        assert_eq!(run_separate(&Separate::default(), 10_000), (10_000, 10_000));
        assert_eq!(
            run_separate64(&Separate64::default(), 10_000),
            (10_000, 10_000)
        );
        assert_eq!(offset_of!(Separate64, b) - offset_of!(Separate64, a), 64);
    }
}
