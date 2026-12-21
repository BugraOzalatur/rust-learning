//! Ordering, fail-fast, panic handling, backpressure, and equivalence with sequential code.
use dataflow::{Pipeline, PipelineError};
use proptest::prelude::*;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

fn ok<T>(it: impl IntoIterator<Item = T>) -> impl Iterator<Item = Result<T, String>> {
    it.into_iter().map(Ok)
}

#[test]
fn preserves_order_despite_uneven_work() {
    let (out, report) = Pipeline::source(ok(0u64..300), 8)
        .map("jitter", 8, |n| {
            std::thread::sleep(Duration::from_micros((n * 7919) % 2000)); // later items often finish first
            Ok(n * 2)
        })
        .collect()
        .unwrap();
    assert_eq!(out, (0..300).map(|n| n * 2).collect::<Vec<_>>());
    assert_eq!(
        report.0.iter().map(|s| s.items).collect::<Vec<_>>(),
        [300, 300]
    );
}

#[test]
fn first_error_stops_an_infinite_source() {
    let produced = Arc::new(AtomicU64::new(0));
    let p = Arc::clone(&produced);
    let src = (0u64..).inspect(move |_| {
        p.fetch_add(1, Ordering::Relaxed);
    });
    let err = Pipeline::source(ok(src), 4)
        .map("check", 4, |n| {
            if n == 100 {
                Err(format!("bad item {n}"))
            } else {
                Ok(n)
            }
        })
        .collect()
        .unwrap_err();
    assert_eq!(
        err,
        PipelineError::Stage {
            stage: "check",
            error: "bad item 100".into()
        }
    );
    // Terminating at all proves the cancellation cascade; the bound shows it stops promptly.
    assert!(
        produced.load(Ordering::Relaxed) < 200,
        "source kept running: {}",
        produced.load(Ordering::Relaxed)
    );
}

#[test]
fn errors_are_reported_in_input_order() {
    // Item 3 fails slowly, item 7 fails fast: the caller must see item 3's error.
    let err = Pipeline::source(ok(0u64..20), 8)
        .map("slow", 8, |n| {
            if n == 3 {
                std::thread::sleep(Duration::from_millis(30));
                return Err("three".to_owned());
            }
            if n == 7 {
                Err("seven".to_owned())
            } else {
                Ok(n)
            }
        })
        .collect()
        .unwrap_err();
    assert_eq!(
        err,
        PipelineError::Stage {
            stage: "slow",
            error: "three".into()
        }
    );
}

#[test]
fn panics_become_errors_without_deadlock() {
    let err = Pipeline::source(ok(0u64..1000), 4)
        .map("boom", 4, |n| {
            assert!(n != 50, "worker panic");
            Ok(n)
        })
        .collect()
        .unwrap_err();
    assert_eq!(err, PipelineError::Panicked { stage: "boom" });
}

#[test]
fn source_panic_is_not_silent_truncation() {
    let src = (0u64..100).map(|n| {
        assert!(n != 10, "source iterator panic");
        Ok::<_, String>(n)
    });
    let err = Pipeline::source(src, 4)
        .map("id", 2, Ok)
        .collect()
        .unwrap_err();
    assert_eq!(err, PipelineError::Panicked { stage: "source" });
}

#[test]
fn source_error_item_propagates() {
    let src = vec![Ok(1u32), Ok(2), Err("unreadable record".to_owned()), Ok(4)];
    let err = Pipeline::source(src, 2)
        .map("id", 2, Ok)
        .collect()
        .unwrap_err();
    assert_eq!(
        err,
        PipelineError::Stage {
            stage: "source",
            error: "unreadable record".into()
        }
    );
}

#[test]
fn backpressure_bounds_items_in_flight() {
    let (capacity, workers) = (4usize, 3usize);
    let produced = Arc::new(AtomicU64::new(0));
    let p = Arc::clone(&produced);
    let src = (0u64..).inspect(move |_| {
        p.fetch_add(1, Ordering::Relaxed);
    });
    let mut max_ahead = 0;
    let consumed = Pipeline::source(ok(src.take(200)), capacity)
        .map("double", workers, |n| Ok(n * 2))
        .fold(0u64, |seen, _| {
            std::thread::sleep(Duration::from_micros(500)); // slow sink
            max_ahead = max_ahead.max(produced.load(Ordering::Relaxed) - (seen + 1));
            seen + 1
        })
        .unwrap()
        .0;
    assert_eq!(consumed, 200);
    // Buffers: source chan (cap) + window (max(cap, 2·workers)) + output chan (cap),
    // plus one item held by each thread (source, dispatcher). Anything above that means unbounded buffering.
    let bound = capacity + capacity.max(2 * workers) + capacity + 2;
    assert!(
        max_ahead <= bound as u64,
        "producer ran {max_ahead} items ahead (bound {bound})"
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]
    #[test]
    fn equals_sequential(data in proptest::collection::vec(any::<u32>(), 0..300), w1 in 1usize..6, w2 in 1usize..6, cap in 1usize..8) {
        let expected: Vec<u64> = data.iter().map(|&x| u64::from(x) * 3).filter(|x| x % 2 == 0).map(|x| x + 1).collect();
        let (out, _) = Pipeline::source(ok(data), cap)
            .map("triple", w1, |x| Ok(u64::from(x) * 3))
            .filter_map("even+1", w2, |x| Ok((x % 2 == 0).then_some(x + 1)))
            .collect()
            .unwrap();
        prop_assert_eq!(out, expected);
    }
}
