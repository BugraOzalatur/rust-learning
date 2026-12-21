//! A minimal multi-task executor: a run queue of tasks plus wakers that re-queue them.

use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::task::{Context, Poll, Wake, Waker};

// ANCHOR: executor
type BoxFuture = Pin<Box<dyn Future<Output = ()> + Send + 'static>>;

/// A spawned task: its future plus a handle to the run queue.
///
/// `Wake` requires `Send + Sync`, because a waker may be called from any
/// thread (for example our timer threads). Hence the `Mutex` around the future.
struct Task {
    future: Mutex<Option<BoxFuture>>,
    queue: Sender<Arc<Task>>,
}

impl Wake for Task {
    /// Waking a task = putting it back on the run queue.
    fn wake(self: Arc<Self>) {
        let queue = self.queue.clone();
        // A send error means the executor is gone; nobody is left to run the task.
        let _ = queue.send(self);
    }
}

/// Single-threaded executor. All spawned tasks run on the thread that calls [`Executor::run`].
pub struct Executor {
    queue_rx: Receiver<Arc<Task>>,
    spawner: Spawner,
}

/// Cloneable handle for spawning tasks, also from inside other tasks.
#[derive(Clone)]
pub struct Spawner {
    queue_tx: Sender<Arc<Task>>,
    live: Arc<AtomicUsize>,
}

impl Spawner {
    /// Spawns a task. The future must be `Send + 'static`: wakers can cross
    /// threads, and the task outlives the caller's stack frame.
    pub fn spawn(&self, future: impl Future<Output = ()> + Send + 'static) {
        self.live.fetch_add(1, Ordering::SeqCst);
        let task = Arc::new(Task {
            future: Mutex::new(Some(Box::pin(future))),
            queue: self.queue_tx.clone(),
        });
        let _ = self.queue_tx.send(task); // the receiver lives as long as the Executor
    }
}

impl Default for Executor {
    fn default() -> Self {
        Self::new()
    }
}

impl Executor {
    /// Creates an executor with an empty run queue.
    #[must_use]
    pub fn new() -> Self {
        // Unbounded queue: a waker must never block. (Real runtimes use lock-free
        // queues and bound the *number of tasks* elsewhere, e.g. with a semaphore.)
        let (queue_tx, queue_rx) = mpsc::channel();
        Self {
            queue_rx,
            spawner: Spawner {
                queue_tx,
                live: Arc::new(AtomicUsize::new(0)),
            },
        }
    }

    /// A spawner for this executor.
    #[must_use]
    pub fn spawner(&self) -> Spawner {
        self.spawner.clone()
    }

    /// Runs until every spawned task has completed.
    ///
    /// The loop takes a woken task, polls it once and either stores the future
    /// back (Pending) or drops it (Ready). Between events the thread blocks in
    /// `recv()`, which is the counterpart of `epoll_wait` in a real runtime.
    pub fn run(&self) {
        while self.spawner.live.load(Ordering::SeqCst) > 0 {
            let Ok(task) = self.queue_rx.recv() else {
                return;
            };
            let mut slot = task.future.lock().unwrap_or_else(PoisonError::into_inner);
            // A task can be woken several times before it is polled, so it may be
            // queued more than once. A completed task has `None` here and is skipped.
            let Some(mut future) = slot.take() else {
                continue;
            };
            let waker = Waker::from(Arc::clone(&task));
            let mut cx = Context::from_waker(&waker);
            match future.as_mut().poll(&mut cx) {
                Poll::Pending => *slot = Some(future),
                Poll::Ready(()) => {
                    self.spawner.live.fetch_sub(1, Ordering::SeqCst);
                }
            }
        }
    }
}
// ANCHOR_END: executor

#[cfg(test)]
mod tests {
    use super::*;
    use crate::futures::{Timer, yield_now};
    use std::time::{Duration, Instant};

    #[test]
    fn tasks_interleave_at_await_points_in_fifo_order() {
        let exec = Executor::new();
        let log = Arc::new(Mutex::new(Vec::new()));
        for id in ['a', 'b'] {
            let log = Arc::clone(&log);
            exec.spawner().spawn(async move {
                for i in 0..3 {
                    log.lock().unwrap().push(format!("{id}{i}"));
                    yield_now().await; // cooperative scheduling point
                }
            });
        }
        exec.run();
        assert_eq!(*log.lock().unwrap(), ["a0", "b0", "a1", "b1", "a2", "b2"]);
    }

    #[test]
    fn many_timers_wait_concurrently_on_one_thread() {
        let exec = Executor::new();
        let done = Arc::new(AtomicUsize::new(0));
        let start = Instant::now();
        for _ in 0..20 {
            let done = Arc::clone(&done);
            exec.spawner().spawn(async move {
                Timer::new(Duration::from_millis(100)).await;
                done.fetch_add(1, Ordering::SeqCst);
            });
        }
        exec.run();
        assert_eq!(done.load(Ordering::SeqCst), 20);
        // Sequential would be >= 2 s. The generous bound keeps loaded CI machines stable.
        assert!(
            start.elapsed() < Duration::from_millis(1000),
            "took {:?}",
            start.elapsed()
        );
    }

    #[test]
    fn tasks_can_spawn_tasks() {
        let exec = Executor::new();
        let spawner = exec.spawner();
        let hits = Arc::new(AtomicUsize::new(0));
        let h = Arc::clone(&hits);
        exec.spawner().spawn(async move {
            for _ in 0..5 {
                let h = Arc::clone(&h);
                spawner.spawn(async move {
                    h.fetch_add(1, Ordering::SeqCst);
                });
            }
        });
        exec.run();
        assert_eq!(hits.load(Ordering::SeqCst), 5);
    }
}
