//! Cancellation safety.
//!
//! In async Rust, **cancellation means dropping a future**. `select!`,
//! `timeout` and aborting a task all drop futures that are suspended at an
//! `.await`. Any state held only in local variables of that future is lost.
//! An async function is *cancel-safe* if dropping it at any `.await` loses
//! no data and breaks no invariant.

use tokio::sync::mpsc;

// ANCHOR: not_cancel_safe
/// **Not cancel-safe.** If this future is dropped after the first `recv`
/// completes but while waiting for the second, the first message is gone:
/// it lived only in the local `a`.
pub async fn recv_pair(rx: &mut mpsc::Receiver<u32>) -> Option<(u32, u32)> {
    let a = rx.recv().await?;
    let b = rx.recv().await?; // ← cancellation here drops `a`
    Some((a, b))
}
// ANCHOR_END: not_cancel_safe

// ANCHOR: cancel_safe
/// **Cancel-safe** version: partial progress is stored in `self`, which
/// outlives any single call. Each `.await` point is itself cancel-safe,
/// because `mpsc::Receiver::recv` is documented as such.
#[derive(Debug)]
pub struct PairReader {
    rx: mpsc::Receiver<u32>,
    first: Option<u32>,
}

impl PairReader {
    /// Wraps a receiver.
    #[must_use]
    pub const fn new(rx: mpsc::Receiver<u32>) -> Self {
        Self { rx, first: None }
    }

    /// Returns the next pair. Safe to use inside `select!` loops.
    pub async fn next_pair(&mut self) -> Option<(u32, u32)> {
        if self.first.is_none() {
            self.first = Some(self.rx.recv().await?);
        }
        let b = self.rx.recv().await?;
        let a = self.first.take()?; // always Some here
        Some((a, b))
    }
}
// ANCHOR_END: cancel_safe

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    use tokio::time::sleep;

    #[tokio::test(start_paused = true)]
    async fn naive_version_loses_a_message_on_timeout() {
        let (tx, mut rx) = mpsc::channel(8);
        tx.send(1).await.unwrap();
        tokio::select! {
            _ = recv_pair(&mut rx) => unreachable!("only one message was sent"),
            () = sleep(Duration::from_millis(10)) => {} // timer wins; recv_pair dropped mid-way
        }
        tx.send(2).await.unwrap();
        tx.send(3).await.unwrap();
        assert_eq!(
            recv_pair(&mut rx).await,
            Some((2, 3)),
            "message 1 was silently lost"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn stateful_version_keeps_partial_progress() {
        let (tx, rx) = mpsc::channel(8);
        let mut reader = PairReader::new(rx);
        tx.send(1).await.unwrap();
        tokio::select! {
            _ = reader.next_pair() => unreachable!(),
            () = sleep(Duration::from_millis(10)) => {}
        }
        tx.send(2).await.unwrap();
        assert_eq!(reader.next_pair().await, Some((1, 2)), "nothing lost");
    }
}
