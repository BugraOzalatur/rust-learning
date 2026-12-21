//! Leaf futures written by hand. These are the bottom of every `.await` chain.

use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};
use std::task::{Context, Poll, Waker};
use std::thread;
use std::time::Duration;

// ANCHOR: timer
/// A future that completes after `duration`.
///
/// The contract of `Future::poll`:
/// 1. If the result is ready, return `Poll::Ready(value)`.
/// 2. Otherwise **arrange for `cx.waker()` to be called** when progress is
///    possible, and return `Poll::Pending`. Returning `Pending` without
///    registering a waker means the task is never polled again: a hang.
///
/// The thread here stands in for an OS event source (epoll, kqueue or IOCP
/// readiness, or a timer wheel in a real runtime).
#[derive(Debug)]
pub struct Timer {
    shared: Arc<Mutex<TimerState>>,
}

#[derive(Debug, Default)]
struct TimerState {
    completed: bool,
    waker: Option<Waker>,
}

impl Timer {
    /// Starts the timer immediately. Futures in Rust are normally lazy; this
    /// one starts its "hardware" eagerly to keep the example small.
    #[must_use]
    pub fn new(duration: Duration) -> Self {
        let shared = Arc::new(Mutex::new(TimerState::default()));
        let thread_shared = Arc::clone(&shared);
        thread::spawn(move || {
            thread::sleep(duration);
            let waker = {
                let mut st = thread_shared.lock().unwrap_or_else(PoisonError::into_inner);
                st.completed = true;
                st.waker.take()
            }; // release the lock before waking, so the woken task doesn't contend for it
            if let Some(w) = waker {
                w.wake();
            }
        });
        Self { shared }
    }
}

impl Future for Timer {
    type Output = ();

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        let mut st = self.shared.lock().unwrap_or_else(PoisonError::into_inner);
        if st.completed {
            return Poll::Ready(());
        }
        // The task may have moved to another executor thread since the last
        // poll, so always keep the *latest* waker. `will_wake` avoids a clone
        // when it is the same waker.
        match &mut st.waker {
            Some(w) if w.will_wake(cx.waker()) => {}
            slot => *slot = Some(cx.waker().clone()),
        }
        Poll::Pending
    }
}
// ANCHOR_END: timer

// ANCHOR: yield_now
/// Returns `Pending` once and immediately wakes itself, giving other tasks a
/// turn. Long CPU loops in async code should yield periodically (cooperative scheduling).
#[must_use]
pub fn yield_now() -> YieldNow {
    YieldNow { yielded: false }
}

/// Future returned by [`yield_now`].
#[derive(Debug)]
pub struct YieldNow {
    yielded: bool,
}

impl Future for YieldNow {
    type Output = ();
    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        if self.yielded {
            Poll::Ready(())
        } else {
            self.yielded = true;
            cx.waker().wake_by_ref(); // "poll me again soon"
            Poll::Pending
        }
    }
}
// ANCHOR_END: yield_now

// ANCHOR: join
/// Polls two futures concurrently **on the same task** and returns both
/// outputs. This is how `tokio::join!` / `futures::join!` work: concurrency
/// without threads.
pub fn join<A: Future, B: Future>(a: A, b: B) -> Join<A, B> {
    Join {
        a: MaybeDone::Pending(Box::pin(a)),
        b: MaybeDone::Pending(Box::pin(b)),
    }
}

/// Future returned by [`join`]. The inner futures are boxed so that `Join` can
/// be `Unpin` without `unsafe` pin projection. Real implementations use
/// `pin-project` or `std::pin::pin!` to avoid the allocation.
pub struct Join<A: Future, B: Future> {
    a: MaybeDone<A>,
    b: MaybeDone<B>,
}

enum MaybeDone<F: Future> {
    Pending(Pin<Box<F>>),
    Done(Option<F::Output>),
}

impl<F: Future> MaybeDone<F> {
    fn poll_once(&mut self, cx: &mut Context<'_>) -> bool {
        match self {
            MaybeDone::Pending(f) => match f.as_mut().poll(cx) {
                Poll::Ready(v) => {
                    *self = MaybeDone::Done(Some(v));
                    true
                }
                Poll::Pending => false,
            },
            MaybeDone::Done(_) => true,
        }
    }
    fn take(&mut self) -> Option<F::Output> {
        match self {
            MaybeDone::Done(v) => v.take(),
            MaybeDone::Pending(_) => None,
        }
    }
}

// `Unpin` is a safe trait. This impl is sound because `Join` never pins
// anything it stores inline: the futures are already behind `Pin<Box<_>>`, and
// the outputs are only ever moved out, never pinned. Without it, `Join` would
// be `!Unpin` whenever an output type is `!Unpin`.
impl<A: Future, B: Future> Unpin for Join<A, B> {}

impl<A: Future, B: Future> Future for Join<A, B> {
    type Output = (A::Output, B::Output);

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        // Poll both on every wakeup: we don't know which one woke us. (Real
        // combinators use per-child wakers to avoid re-polling the idle side.)
        let a_done = self.a.poll_once(cx);
        let b_done = self.b.poll_once(cx);
        if a_done && b_done {
            match (self.a.take(), self.b.take()) {
                (Some(a), Some(b)) => Poll::Ready((a, b)),
                _ => panic!("`Join` polled after completion"),
            }
        } else {
            Poll::Pending
        }
    }
}
// ANCHOR_END: join
