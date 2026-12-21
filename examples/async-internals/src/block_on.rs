//! The smallest correct executor: run one future to completion on the current thread.

use std::future::Future;
use std::pin::pin;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};
use std::thread::{self, Thread};

// ANCHOR: block_on
/// Waking means "unpark the thread that is blocked in `block_on`".
struct ThreadWaker(Thread);

impl Wake for ThreadWaker {
    fn wake(self: Arc<Self>) {
        self.0.unpark();
    }
    fn wake_by_ref(self: &Arc<Self>) {
        self.0.unpark();
    }
}

/// Polls `future` until it completes, parking the thread while it is pending.
///
/// `std::task::Wake` builds a `Waker` from an `Arc`, with no `unsafe`
/// `RawWakerVTable` needed. `thread::park` may return spuriously; that is
/// harmless here because we simply poll again.
pub fn block_on<F: Future>(future: F) -> F::Output {
    let mut future = pin!(future); // pinned on this stack frame; it never moves again
    let waker = Waker::from(Arc::new(ThreadWaker(thread::current())));
    let mut cx = Context::from_waker(&waker);
    loop {
        match future.as_mut().poll(&mut cx) {
            Poll::Ready(output) => return output,
            Poll::Pending => thread::park(), // sleep until some event source calls wake()
        }
    }
}
// ANCHOR_END: block_on

#[cfg(test)]
mod tests {
    use super::*;
    use crate::futures::{Timer, join, yield_now};
    use std::time::{Duration, Instant};

    #[test]
    fn runs_plain_async_blocks() {
        assert_eq!(block_on(async { 40 + 2 }), 42);
    }

    #[test]
    fn awaits_timers_and_yields() {
        let out = block_on(async {
            yield_now().await;
            Timer::new(Duration::from_millis(5)).await;
            "done"
        });
        assert_eq!(out, "done");
    }

    #[test]
    fn join_waits_concurrently_not_sequentially() {
        let start = Instant::now();
        let ((), ()) = block_on(join(
            Timer::new(Duration::from_millis(150)),
            Timer::new(Duration::from_millis(150)),
        ));
        let elapsed = start.elapsed();
        assert!(elapsed >= Duration::from_millis(150));
        // Sequential awaiting would take >= 300 ms. The generous bound keeps the test stable on loaded CI.
        assert!(elapsed < Duration::from_millis(290), "took {elapsed:?}");
    }
}
