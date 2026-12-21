//! Scoped threads: borrow from the caller's stack, with all threads joined before returning.

use std::num::NonZeroUsize;
use std::thread;

// ANCHOR: chunked_sum
/// Sums a slice on `workers` OS threads. `thread::scope` guarantees every
/// spawned thread finishes before the scope returns, so the threads may
/// borrow `data` directly: no `Arc`, no `'static` bound, no copying.
#[must_use]
pub fn parallel_sum(data: &[u64], workers: NonZeroUsize) -> u64 {
    if data.is_empty() {
        return 0;
    }
    let chunk_len = data.len().div_ceil(workers.get());
    thread::scope(|s| {
        let handles: Vec<_> = data
            .chunks(chunk_len)
            .map(|chunk| s.spawn(move || chunk.iter().sum::<u64>()))
            .collect();
        // join() returns Err if the thread panicked. Re-raising the panic keeps
        // the original message instead of hiding it behind a new one.
        handles
            .into_iter()
            .map(|h| h.join().unwrap_or_else(|p| std::panic::resume_unwind(p)))
            .sum()
    })
}
// ANCHOR_END: chunked_sum

/// A sensible default worker count: the parallelism the OS reports, or 1.
#[must_use]
pub fn default_workers() -> NonZeroUsize {
    thread::available_parallelism().unwrap_or(NonZeroUsize::MIN)
}

// ANCHOR: scoped_mut
/// Scoped threads can also take *disjoint mutable* borrows: each thread gets
/// its own `&mut` chunk, which the borrow checker proves never overlap.
pub fn parallel_scale(data: &mut [f64], factor: f64, workers: NonZeroUsize) {
    let chunk_len = data.len().div_ceil(workers.get()).max(1);
    thread::scope(|s| {
        for chunk in data.chunks_mut(chunk_len) {
            s.spawn(move || chunk.iter_mut().for_each(|x| *x *= factor));
        }
    }); // implicit join of all threads; a panic in any of them propagates here
}
// ANCHOR_END: scoped_mut

#[cfg(test)]
mod tests {
    use super::*;

    fn nz(n: usize) -> NonZeroUsize {
        NonZeroUsize::new(n).unwrap()
    }

    #[test]
    fn sum_matches_sequential_for_any_worker_count() {
        let data: Vec<u64> = (1..=10_001).collect();
        let expected: u64 = data.iter().sum();
        for w in [1, 2, 3, 7, 64, 20_000] {
            assert_eq!(parallel_sum(&data, nz(w)), expected, "workers={w}");
        }
        assert_eq!(parallel_sum(&[], nz(4)), 0);
    }

    #[test]
    fn scale_in_place() {
        let mut v = vec![1.0, 2.0, 3.0, 4.0, 5.0];
        parallel_scale(&mut v, 2.0, nz(2));
        assert_eq!(v, [2.0, 4.0, 6.0, 8.0, 10.0]);
        let mut empty: Vec<f64> = vec![];
        parallel_scale(&mut empty, 2.0, nz(3));
    }

    #[test]
    fn panics_propagate_from_scoped_threads() {
        let r = std::panic::catch_unwind(|| {
            thread::scope(|s| {
                s.spawn(|| panic!("worker failed"));
            });
        });
        assert!(r.is_err());
    }
}
