//! What `async fn` compiles to, written out by hand.
//!
//! The compiler turns an `async fn` into an anonymous type that implements
//! `Future`. It is an enum-like state machine with one state per `.await`
//! point, and it stores every local that is still needed after that point.
//! The hand-written [`SumAfterDelays`] below mirrors [`sum_after_delays`]
//! state for state. (The real generated type is a coroutine with layout
//! optimizations; its exact shape is an implementation detail.)

use crate::futures::Timer;
use std::future::Future;
use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::Duration;

// ANCHOR: async_fn
/// The async function as you would write it.
pub async fn sum_after_delays(d1: Duration, d2: Duration) -> u64 {
    let start = 1u64; // live across the first .await → stored in the state machine
    Timer::new(d1).await;
    let mid = start + 10; // live across the second .await
    Timer::new(d2).await;
    mid + 100
}
// ANCHOR_END: async_fn

// ANCHOR: manual
/// The same logic as an explicit state machine.
///
/// Calling `sum_after_delays(..)` runs **no code**. It only builds the future
/// in its `Start` state. Work begins on the first `poll`. That's why futures
/// are lazy, and why a future that is never awaited (or spawned) does nothing.
#[derive(Debug)]
pub enum SumAfterDelays {
    /// Arguments captured; nothing executed yet.
    Start {
        /// First delay.
        d1: Duration,
        /// Second delay.
        d2: Duration,
    },
    /// Suspended at the first `.await`. Holds the locals still needed later.
    AwaitingFirst {
        /// `start` is used after this await.
        start: u64,
        /// `d2` is used after this await.
        d2: Duration,
        /// The sub-future being awaited.
        timer: Timer,
    },
    /// Suspended at the second `.await`.
    AwaitingSecond {
        /// `mid` is used after this await. `start` and `d2` are dead, so not stored.
        mid: u64,
        /// The sub-future being awaited.
        timer: Timer,
    },
    /// Returned `Ready`; polling again is a contract violation.
    Done,
}

impl SumAfterDelays {
    /// Equivalent of calling the async fn: captures arguments, runs nothing.
    #[must_use]
    pub const fn new(d1: Duration, d2: Duration) -> Self {
        Self::Start { d1, d2 }
    }
}

impl Future for SumAfterDelays {
    type Output = u64;

    // `Timer` is `Unpin` (it only holds an `Arc`), so this enum is `Unpin` and
    // `&mut *self` is allowed without unsafe. Compiler-generated futures can hold
    // references to their own locals across awaits. That makes them `!Unpin`,
    // and it is exactly why `poll` takes `Pin<&mut Self>`.
    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<u64> {
        loop {
            match &mut *self {
                SumAfterDelays::Start { d1, d2 } => {
                    let start = 1u64;
                    let timer = Timer::new(*d1);
                    *self = SumAfterDelays::AwaitingFirst {
                        start,
                        d2: *d2,
                        timer,
                    };
                }
                SumAfterDelays::AwaitingFirst { start, d2, timer } => {
                    match Pin::new(timer).poll(cx) {
                        Poll::Pending => return Poll::Pending, // ← the `.await` suspension point
                        Poll::Ready(()) => {
                            let mid = *start + 10;
                            let timer = Timer::new(*d2);
                            *self = SumAfterDelays::AwaitingSecond { mid, timer };
                        }
                    }
                }
                SumAfterDelays::AwaitingSecond { mid, timer } => match Pin::new(timer).poll(cx) {
                    Poll::Pending => return Poll::Pending,
                    Poll::Ready(()) => {
                        let out = *mid + 100;
                        *self = SumAfterDelays::Done;
                        return Poll::Ready(out);
                    }
                },
                SumAfterDelays::Done => panic!("`SumAfterDelays` polled after completion"),
            }
        }
    }
}
// ANCHOR_END: manual

// ANCHOR: sizes
/// Locals that live across an `.await` make the future bigger; locals that
/// die before it do not. Returns `(size_holding_buffer, size_not_holding)`.
#[must_use]
pub fn future_sizes() -> (usize, usize) {
    let holds = async {
        let buf = [7u8; 1024];
        crate::futures::yield_now().await;
        buf.iter().map(|&b| u32::from(b)).sum::<u32>() // buf is used after the await
    };
    let drops = async {
        let sum = {
            let buf = [7u8; 1024];
            buf.iter().map(|&b| u32::from(b)).sum::<u32>() // buf dies before the await
        };
        crate::futures::yield_now().await;
        sum
    };
    (std::mem::size_of_val(&holds), std::mem::size_of_val(&drops))
}
// ANCHOR_END: sizes

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block_on::block_on;

    #[test]
    fn hand_written_and_compiler_generated_agree() {
        let d = Duration::from_millis(1);
        assert_eq!(block_on(sum_after_delays(d, d)), 111);
        assert_eq!(block_on(SumAfterDelays::new(d, d)), 111);
    }

    #[test]
    fn locals_live_across_await_are_stored_in_the_future() {
        let (holds, drops) = future_sizes();
        // Logically necessary: the buffer must be stored to survive the suspension.
        assert!(holds >= 1024, "holds = {holds}");
        // Observation, not a language guarantee: current rustc does not store dead locals.
        assert!(drops < holds, "drops = {drops}, holds = {holds}");
    }
}
