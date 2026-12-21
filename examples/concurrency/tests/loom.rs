//! Loom model checks. These are only compiled with `--cfg loom`:
//!
//! ```text
//! RUSTFLAGS="--cfg loom" cargo test -p concurrency-examples --test loom --release
//! ```
//!
//! Loom runs each closure many times, exhaustively exploring thread
//! interleavings and the values a load is *allowed* to return under the C++20
//! memory model that Rust uses. A test passes only if every execution passes.
#![cfg(loom)]

use concurrency_examples::atomics::{HitCounter, Mailbox};
use loom::sync::Arc;
use loom::thread;

// ANCHOR: loom_model
#[test]
fn release_acquire_publication_is_correct() {
    loom::model(|| {
        let m = Arc::new(Mailbox::new());
        let writer = {
            let m = Arc::clone(&m);
            thread::spawn(move || m.publish(42))
        };
        // In every interleaving the reader sees either nothing or exactly 42.
        if let Some(v) = m.try_read() {
            assert_eq!(v, 42);
        }
        writer.join().unwrap();
        assert_eq!(m.try_read(), Some(42));
    });
}
// ANCHOR_END: loom_model

#[test]
#[should_panic(expected = "stale read")]
fn relaxed_publication_is_broken() {
    loom::model(|| {
        let m = Arc::new(Mailbox::new());
        let writer = {
            let m = Arc::clone(&m);
            thread::spawn(move || m.publish_relaxed_bug(42))
        };
        if let Some(v) = m.try_read_relaxed_bug() {
            // Loom finds an execution where the flag is visible but the data is not.
            assert_eq!(v, 42, "stale read");
        }
        writer.join().unwrap();
    });
}

#[test]
fn relaxed_counter_never_loses_increments() {
    loom::model(|| {
        let c = Arc::new(HitCounter::default());
        let handles: Vec<_> = (0..2)
            .map(|_| {
                let c = Arc::clone(&c);
                thread::spawn(move || {
                    c.hit();
                })
            })
            .collect();
        for h in handles {
            h.join().unwrap();
        }
        assert_eq!(c.get(), 2);
    });
}
