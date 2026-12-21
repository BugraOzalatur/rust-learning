//! A bounded blocking queue built from `Mutex` + `Condvar`.
//!
//! In production use `std::sync::mpsc::sync_channel` or `crossbeam-channel`.
//! This implementation shows what such channels do internally.

use std::collections::VecDeque;
use std::sync::{Condvar, Mutex, PoisonError};
use std::time::Duration;

// ANCHOR: queue
/// Fixed-capacity multi-producer multi-consumer queue.
#[derive(Debug)]
pub struct BoundedQueue<T> {
    state: Mutex<State<T>>,
    not_empty: Condvar,
    not_full: Condvar,
    capacity: usize,
}

#[derive(Debug)]
struct State<T> {
    items: VecDeque<T>,
    closed: bool,
}

/// Returned by `push` once the queue is closed.
#[derive(Debug, PartialEq, Eq)]
pub struct Closed<T>(pub T);

impl<T> BoundedQueue<T> {
    /// Creates a queue holding at most `capacity` items (minimum 1).
    #[must_use]
    pub fn new(capacity: usize) -> Self {
        let capacity = capacity.max(1);
        Self {
            state: Mutex::new(State {
                items: VecDeque::with_capacity(capacity),
                closed: false,
            }),
            not_empty: Condvar::new(),
            not_full: Condvar::new(),
            capacity,
        }
    }

    /// Blocks while full (backpressure).
    ///
    /// # Errors
    /// Returns the item if the queue was closed.
    pub fn push(&self, item: T) -> Result<(), Closed<T>> {
        let guard = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        // `wait_while` re-checks the condition after every wakeup. Condvars allow
        // spurious wakeups, so a bare `wait()` without a loop is a bug.
        let mut st = self
            .not_full
            .wait_while(guard, |s| s.items.len() >= self.capacity && !s.closed)
            .unwrap_or_else(PoisonError::into_inner);
        if st.closed {
            return Err(Closed(item));
        }
        st.items.push_back(item);
        drop(st); // release the lock before notifying, so the woken thread doesn't block on it
        self.not_empty.notify_one();
        Ok(())
    }

    /// Blocks until an item is available. Returns `None` once the queue is closed **and** drained.
    pub fn pop(&self) -> Option<T> {
        let guard = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let mut st = self
            .not_empty
            .wait_while(guard, |s| s.items.is_empty() && !s.closed)
            .unwrap_or_else(PoisonError::into_inner);
        let item = st.items.pop_front();
        drop(st);
        if item.is_some() {
            self.not_full.notify_one();
        }
        item
    }

    /// Like `pop`, but gives up after `timeout`. Every blocking call should have a timeout variant.
    pub fn pop_timeout(&self, timeout: Duration) -> Option<T> {
        let guard = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let (mut st, _timed_out) = self
            .not_empty
            .wait_timeout_while(guard, timeout, |s| s.items.is_empty() && !s.closed)
            .unwrap_or_else(PoisonError::into_inner);
        let item = st.items.pop_front();
        drop(st);
        if item.is_some() {
            self.not_full.notify_one();
        }
        item
    }

    /// Closes the queue: pending items can still be popped, new pushes fail,
    /// and every blocked thread wakes up.
    pub fn close(&self) {
        self.state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .closed = true;
        self.not_empty.notify_all();
        self.not_full.notify_all();
    }
}
// ANCHOR_END: queue

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread;

    #[test]
    fn producers_and_consumers_transfer_everything_exactly_once() {
        let q = BoundedQueue::new(3);
        let mut received: Vec<u32> = thread::scope(|s| {
            let consumers: Vec<_> = (0..3)
                .map(|_| {
                    s.spawn(|| {
                        let mut got = Vec::new();
                        while let Some(v) = q.pop() {
                            got.push(v);
                        }
                        got
                    })
                })
                .collect();
            let producers: Vec<_> = (0..4u32)
                .map(|p| {
                    let q = &q;
                    s.spawn(move || (0..250).for_each(|i| q.push(p * 1000 + i).unwrap()))
                })
                .collect();
            for p in producers {
                p.join().unwrap();
            }
            q.close();
            consumers
                .into_iter()
                .flat_map(|c| c.join().unwrap())
                .collect()
        });
        received.sort_unstable();
        let mut expected: Vec<u32> = (0..4)
            .flat_map(|p| (0..250).map(move |i| p * 1000 + i))
            .collect();
        expected.sort_unstable();
        assert_eq!(received, expected);
    }

    #[test]
    fn close_rejects_pushes_and_drains() {
        let q = BoundedQueue::new(2);
        q.push(1).unwrap();
        q.close();
        assert_eq!(q.push(2), Err(Closed(2)));
        assert_eq!(q.pop(), Some(1));
        assert_eq!(q.pop(), None);
    }

    #[test]
    fn pop_timeout_returns_none_when_empty() {
        let q: BoundedQueue<u8> = BoundedQueue::new(1);
        assert_eq!(q.pop_timeout(Duration::from_millis(10)), None);
    }
}
