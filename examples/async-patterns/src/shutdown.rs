//! Graceful shutdown of a worker service.

use std::future::Future;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use tokio::sync::{Mutex, mpsc};
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;

// ANCHOR: service
/// What happened during shutdown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShutdownReport {
    /// Jobs that ran to completion.
    pub completed: usize,
    /// Workers that had to be aborted because the grace period expired.
    pub aborted_workers: usize,
}

/// Runs `workers` tasks that take jobs from a bounded queue until `token` is
/// cancelled or the queue closes. Then:
///
/// 1. **Stop intake.** Workers stop taking new jobs, but a job already
///    started is allowed to finish. Cancellation is checked only between jobs.
/// 2. **Grace period.** Wait up to `grace` for in-flight jobs.
/// 3. **Force.** Abort the workers still running and report how many there were.
///
/// The receiver is shared through a `tokio::sync::Mutex` because the lock *is*
/// held across `.await` (waiting in `recv`). That is the case where an async
/// mutex is the right tool.
pub async fn run_workers<J, F, Fut>(
    jobs: mpsc::Receiver<J>,
    workers: usize,
    token: CancellationToken,
    grace: Duration,
    handler: F,
) -> ShutdownReport
where
    J: Send + 'static,
    F: Fn(J) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = ()> + Send + 'static,
{
    let jobs = Arc::new(Mutex::new(jobs));
    let handler = Arc::new(handler);
    let completed = Arc::new(AtomicUsize::new(0));
    let mut set = JoinSet::new();

    for _ in 0..workers.max(1) {
        let (jobs, handler, completed, token) = (
            Arc::clone(&jobs),
            Arc::clone(&handler),
            Arc::clone(&completed),
            token.clone(),
        );
        set.spawn(async move {
            loop {
                let next = tokio::select! {
                    biased; // check cancellation first, so we never start a job after shutdown began
                    () = token.cancelled() => None,
                    job = async { jobs.lock().await.recv().await } => job,
                };
                let Some(job) = next else { break };
                handler(job).await; // not raced against cancellation: in-flight work completes
                completed.fetch_add(1, Ordering::SeqCst);
            }
        });
    }

    // Wait for a shutdown signal *or* for all workers to exit (queue closed and drained).
    tokio::select! {
        () = token.cancelled() => {}
        () = async { while set.join_next().await.is_some() {} } => {}
    }

    let drained =
        tokio::time::timeout(grace, async { while set.join_next().await.is_some() {} }).await;
    let aborted_workers = if drained.is_ok() { 0 } else { set.len() };
    set.abort_all(); // also happens on drop; explicit for clarity
    while set.join_next().await.is_some() {}

    ShutdownReport {
        completed: completed.load(Ordering::SeqCst),
        aborted_workers,
    }
}
// ANCHOR_END: service

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn closing_the_queue_drains_everything() {
        let (tx, rx) = mpsc::channel(4);
        let token = CancellationToken::new();
        let svc = tokio::spawn(run_workers(
            rx,
            2,
            token,
            Duration::from_secs(1),
            |_: u32| async {
                tokio::time::sleep(Duration::from_millis(10)).await;
            },
        ));
        for i in 0..10 {
            tx.send(i).await.unwrap(); // bounded: waits when the queue is full (backpressure)
        }
        drop(tx);
        assert_eq!(
            svc.await.unwrap(),
            ShutdownReport {
                completed: 10,
                aborted_workers: 0
            }
        );
    }

    #[tokio::test(start_paused = true)]
    async fn in_flight_jobs_finish_within_grace_period() {
        let (tx, rx) = mpsc::channel(16);
        let token = CancellationToken::new();
        let svc = tokio::spawn(run_workers(
            rx,
            2,
            token.clone(),
            Duration::from_secs(5),
            |_: u32| async { tokio::time::sleep(Duration::from_secs(1)).await },
        ));
        for i in 0..10 {
            tx.send(i).await.unwrap();
        }
        tokio::time::sleep(Duration::from_millis(1500)).await; // 2 done, 2 in flight
        token.cancel();
        let report = svc.await.unwrap();
        assert_eq!(
            report,
            ShutdownReport {
                completed: 4,
                aborted_workers: 0
            }
        );
    }

    #[tokio::test(start_paused = true)]
    async fn stuck_jobs_are_aborted_after_grace() {
        let (tx, rx) = mpsc::channel(4);
        let token = CancellationToken::new();
        let svc = tokio::spawn(run_workers(
            rx,
            1,
            token.clone(),
            Duration::from_millis(100),
            |_: u32| std::future::pending::<()>(), // never finishes
        ));
        tx.send(1).await.unwrap();
        tokio::time::sleep(Duration::from_millis(10)).await;
        token.cancel();
        assert_eq!(
            svc.await.unwrap(),
            ShutdownReport {
                completed: 0,
                aborted_workers: 1
            }
        );
    }
}
