//! `std::collections` beyond `Vec`: entry API, ordered maps, heaps and deques.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap, HashMap, HashSet, VecDeque};

// ANCHOR: entry
/// Groups words by their first letter with the entry API: one hash lookup per word,
/// instead of `contains_key` followed by `insert` or `get_mut`.
#[must_use]
pub fn group_by_initial<'a>(words: &[&'a str]) -> BTreeMap<char, Vec<&'a str>> {
    let mut groups: BTreeMap<char, Vec<&'a str>> = BTreeMap::new();
    for w in words {
        if let Some(c) = w.chars().next() {
            groups.entry(c).or_default().push(w);
        }
    }
    groups
}
// ANCHOR_END: entry

// ANCHOR: range
/// Events in `[from, to)` from a time-ordered map: a `BTreeMap` answers range queries in
/// O(log n + k); a `HashMap` would have to scan everything.
#[must_use]
pub fn events_between(log: &BTreeMap<u64, String>, from: u64, to: u64) -> Vec<&str> {
    log.range(from..to).map(|(_, e)| e.as_str()).collect()
}
// ANCHOR_END: range

// ANCHOR: heap
/// The `k` largest values in O(n log k) with a min-heap of size `k`
/// (`BinaryHeap` is a max-heap; `Reverse` flips the order).
#[must_use]
pub fn top_k(values: &[i64], k: usize) -> Vec<i64> {
    let mut heap = BinaryHeap::with_capacity(k + 1);
    for &v in values {
        heap.push(Reverse(v));
        if heap.len() > k {
            heap.pop(); // drop the smallest
        }
    }
    let mut out: Vec<i64> = heap.into_iter().map(|Reverse(v)| v).collect();
    out.sort_unstable_by(|a, b| b.cmp(a));
    out
}
// ANCHOR_END: heap

// ANCHOR: deque
/// Moving average over the last `window` values, with a `VecDeque` as a ring buffer.
#[derive(Debug)]
pub struct MovingAverage {
    window: usize,
    values: VecDeque<f64>,
    sum: f64,
}

impl MovingAverage {
    /// `window` must be at least 1 (a window of 0 is treated as 1).
    #[must_use]
    pub fn new(window: usize) -> Self {
        let window = window.max(1);
        Self {
            window,
            values: VecDeque::with_capacity(window),
            sum: 0.0,
        }
    }

    /// Adds a value and returns the current average.
    pub fn push(&mut self, v: f64) -> f64 {
        self.values.push_back(v);
        self.sum += v;
        if self.values.len() > self.window {
            self.sum -= self.values.pop_front().unwrap_or(0.0);
        }
        self.sum / self.values.len() as f64
    }
}
// ANCHOR_END: deque

// ANCHOR: dedup
/// Removes duplicates while keeping first-occurrence order. `HashSet::insert` returns whether
/// the value was new, so one call both checks and records.
#[must_use]
pub fn dedup_stable(items: &[&str]) -> Vec<String> {
    let mut seen = HashSet::new();
    items
        .iter()
        .filter(|s| seen.insert(**s))
        .map(|s| (*s).to_owned())
        .collect()
}
// ANCHOR_END: dedup

/// Counts with a `HashMap`, returned sorted by count (descending) then key, for stable output.
#[must_use]
pub fn counts_sorted(items: &[&str]) -> Vec<(String, usize)> {
    let mut m: HashMap<&str, usize> = HashMap::new();
    for i in items {
        *m.entry(i).or_insert(0) += 1;
    }
    let mut v: Vec<(String, usize)> = m.into_iter().map(|(k, c)| (k.to_owned(), c)).collect();
    v.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collections_behave_as_documented() {
        let g = group_by_initial(&["apple", "avocado", "banana", "", "blueberry"]);
        assert_eq!(g[&'a'], ["apple", "avocado"]);
        assert_eq!(
            g.keys().collect::<Vec<_>>(),
            [&'a', &'b'],
            "BTreeMap iterates in key order"
        );

        let log: BTreeMap<u64, String> =
            [(10, "boot"), (20, "login"), (30, "error"), (40, "logout")]
                .into_iter()
                .map(|(t, e)| (t, e.to_owned()))
                .collect();
        assert_eq!(events_between(&log, 15, 40), ["login", "error"]);

        assert_eq!(top_k(&[5, 1, 9, 3, 9, 7], 3), [9, 9, 7]);
        assert_eq!(top_k(&[1, 2], 5), [2, 1]);
        assert!(top_k(&[1, 2], 0).is_empty());

        let mut ma = MovingAverage::new(3);
        let avgs: Vec<f64> = [3.0, 6.0, 9.0, 12.0]
            .into_iter()
            .map(|v| ma.push(v))
            .collect();
        assert_eq!(avgs, [3.0, 4.5, 6.0, 9.0]);

        assert_eq!(dedup_stable(&["b", "a", "b", "c", "a"]), ["b", "a", "c"]);
        assert_eq!(
            counts_sorted(&["x", "y", "x", "z", "y", "x"])[0],
            ("x".to_owned(), 3)
        );
    }
}
