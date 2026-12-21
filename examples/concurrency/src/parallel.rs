//! Data parallelism with Rayon: work stealing, `par_iter`, `join`.

use rayon::prelude::*;
use std::collections::HashMap;

// ANCHOR: par_word_count
/// Parallel word frequency count: map each line to a local map, then reduce.
///
/// No locks: each Rayon task builds its own `HashMap`, and the maps are merged
/// pairwise. Shared-`Mutex<HashMap>` versions contend on every word.
#[must_use]
pub fn word_count(lines: &[&str]) -> HashMap<String, usize> {
    lines
        .par_iter()
        .fold(HashMap::new, |mut acc, line| {
            for w in line.split_whitespace() {
                *acc.entry(w.to_lowercase()).or_insert(0) += 1;
            }
            acc
        })
        .reduce(HashMap::new, |mut a, b| {
            for (k, v) in b {
                *a.entry(k).or_insert(0) += v;
            }
            a
        })
}
// ANCHOR_END: par_word_count

// ANCHOR: join
/// Divide-and-conquer with `rayon::join`: both halves *may* run in parallel.
/// Below a cutoff it switches to sequential code, because splitting tiny
/// tasks costs more than it saves.
#[must_use]
pub fn parallel_max(xs: &[i64]) -> Option<i64> {
    const SEQUENTIAL_CUTOFF: usize = 4096;
    if xs.len() <= SEQUENTIAL_CUTOFF {
        return xs.iter().copied().max();
    }
    let (left, right) = xs.split_at(xs.len() / 2);
    let (a, b) = rayon::join(|| parallel_max(left), || parallel_max(right));
    a.max(b)
}
// ANCHOR_END: join

/// Sequential baseline used by the benchmarks.
#[must_use]
pub fn sum_of_squares_seq(xs: &[u64]) -> u64 {
    xs.iter()
        .map(|x| x.wrapping_mul(*x))
        .fold(0, u64::wrapping_add)
}

/// Rayon version: one-word change from the sequential code.
#[must_use]
pub fn sum_of_squares_par(xs: &[u64]) -> u64 {
    xs.par_iter()
        .map(|x| x.wrapping_mul(*x))
        .reduce(|| 0, u64::wrapping_add)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn word_count_matches_sequential() {
        let lines = ["The cat", "the dog", "THE end"];
        let counts = word_count(&lines);
        assert_eq!(counts["the"], 3);
        assert_eq!(counts["cat"], 1);
        assert_eq!(counts.len(), 4);
    }

    #[test]
    fn parallel_max_matches_iter_max() {
        let xs: Vec<i64> = (0..100_000)
            .map(|i| (i * 7919) % 100_003 - 50_000)
            .collect();
        assert_eq!(parallel_max(&xs), xs.iter().copied().max());
        assert_eq!(parallel_max(&[]), None);
    }

    #[test]
    fn par_and_seq_agree_even_with_wrapping() {
        let xs: Vec<u64> = (0..50_000).map(|i| i * u64::from(u32::MAX)).collect();
        assert_eq!(sum_of_squares_par(&xs), sum_of_squares_seq(&xs));
    }
}
