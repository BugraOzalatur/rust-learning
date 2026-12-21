//! Message passing: bounded channels, pipelines, worker pools and shutdown by disconnection.

use std::sync::mpsc::{self, Receiver, SyncSender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

// ANCHOR: pipeline
/// A three-stage pipeline: parse → filter → aggregate, each stage on its own
/// thread, connected by **bounded** channels (`sync_channel`).
///
/// Bounded channels give *backpressure*: if the aggregator falls behind, the
/// parser blocks on `send` instead of buffering the whole input in memory.
/// Shutdown is implicit. When a stage finishes, it drops its `Sender`, the
/// next stage's `recv` loop ends, and the shutdown cascades down the pipeline.
///
/// # Errors
/// Returns the first line that failed to parse.
pub fn sum_of_even_numbers(lines: Vec<String>, capacity: usize) -> Result<i64, String> {
    let (num_tx, num_rx) = mpsc::sync_channel::<Result<i64, String>>(capacity);
    let (even_tx, even_rx) = mpsc::sync_channel::<i64>(capacity);

    let parser = thread::spawn(move || {
        for line in lines {
            let parsed = line.trim().parse::<i64>().map_err(|_| line.clone());
            let failed = parsed.is_err();
            // `send` fails only if the receiver hung up; then there's no one to work for.
            if num_tx.send(parsed).is_err() || failed {
                break; // stop at the first error: no point parsing the rest
            }
        }
    });

    let filter = thread::spawn(move || -> Result<(), String> {
        for item in num_rx {
            let n = item?; // forward the parse error to the joiner
            if n % 2 == 0 && even_tx.send(n).is_err() {
                break;
            }
        }
        Ok(())
    });

    let total: i64 = even_rx.iter().sum(); // runs on the calling thread

    parser.join().map_err(|_| "parser panicked".to_owned())?;
    filter.join().map_err(|_| "filter panicked".to_owned())??;
    Ok(total)
}
// ANCHOR_END: pipeline

// ANCHOR: worker_pool
/// A fixed-size worker pool over a shared, bounded job queue.
///
/// `std::sync::mpsc::Receiver` is single-consumer, so the workers share it
/// through a `Mutex`. Each worker holds the lock only long enough to take
/// one job. (`crossbeam-channel` provides a multi-consumer channel without
/// the mutex. Rayon or a ready-made pool is often the better production choice.)
pub struct WorkerPool<T: Send + 'static> {
    jobs: Option<SyncSender<T>>,
    workers: Vec<JoinHandle<()>>,
}

impl<T: Send + 'static> WorkerPool<T> {
    /// Starts `size` workers that run `handler` on every submitted job.
    /// The queue holds at most `capacity` pending jobs (`capacity` may be 0:
    /// a rendezvous channel where `submit` waits for a free worker).
    pub fn new<F>(size: usize, capacity: usize, handler: F) -> Self
    where
        F: Fn(T) + Send + Sync + 'static,
    {
        let (tx, rx) = mpsc::sync_channel::<T>(capacity);
        let rx: Arc<Mutex<Receiver<T>>> = Arc::new(Mutex::new(rx));
        let handler = Arc::new(handler);
        let workers = (0..size.max(1))
            .map(|_| {
                let rx = Arc::clone(&rx);
                let handler = Arc::clone(&handler);
                thread::spawn(move || {
                    loop {
                        // The guard is a temporary, dropped at the end of this
                        // statement, so the lock is NOT held while the job runs.
                        let job = rx
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner)
                            .recv();
                        match job {
                            Ok(job) => handler(job),
                            Err(_) => break, // all senders dropped: shut down
                        }
                    }
                })
            })
            .collect();
        Self {
            jobs: Some(tx),
            workers,
        }
    }

    /// Submits a job, blocking while the queue is full (backpressure).
    ///
    /// # Errors
    /// Returns the job back if every worker has exited.
    pub fn submit(&self, job: T) -> Result<(), T> {
        match &self.jobs {
            Some(tx) => tx.send(job).map_err(|e| e.0),
            None => Err(job),
        }
    }

    /// Graceful shutdown: stop accepting jobs, drain the queue, join the workers.
    /// Returns how many workers panicked.
    pub fn shutdown(mut self) -> usize {
        self.close()
    }

    fn close(&mut self) -> usize {
        drop(self.jobs.take()); // disconnect: workers finish queued jobs, then exit
        self.workers
            .drain(..)
            .map(JoinHandle::join)
            .filter(Result::is_err)
            .count()
    }
}

impl<T: Send + 'static> Drop for WorkerPool<T> {
    fn drop(&mut self) {
        let _panicked = self.close(); // best effort; call shutdown() to observe panics
    }
}
// ANCHOR_END: worker_pool

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    #[test]
    fn pipeline_sums_evens() {
        let lines: Vec<String> = (1..=100).map(|n| n.to_string()).collect();
        assert_eq!(sum_of_even_numbers(lines, 4), Ok(2550));
    }

    #[test]
    fn pipeline_reports_first_bad_line() {
        let lines = vec!["2".into(), "oops".into(), "4".into()];
        assert_eq!(sum_of_even_numbers(lines, 1), Err("oops".into()));
    }

    #[test]
    fn pipeline_works_with_rendezvous_channels() {
        let lines = vec!["2".into(), "3".into(), "8".into()];
        assert_eq!(sum_of_even_numbers(lines, 0), Ok(10));
    }

    #[test]
    fn pool_processes_every_job_before_shutdown() {
        let total = Arc::new(AtomicU64::new(0));
        let t = Arc::clone(&total);
        let pool = WorkerPool::new(4, 2, move |n: u64| {
            t.fetch_add(n, Ordering::Relaxed);
        });
        for n in 1..=1000 {
            pool.submit(n).unwrap();
        }
        assert_eq!(pool.shutdown(), 0);
        assert_eq!(total.load(Ordering::Relaxed), 500_500);
    }

    #[test]
    fn pool_counts_panicked_workers() {
        let pool = WorkerPool::new(2, 0, |n: u32| assert!(n != 13, "unlucky job"));
        pool.submit(13).unwrap();
        // The panicking worker is gone; the other one still takes jobs.
        pool.submit(1).unwrap();
        assert_eq!(pool.shutdown(), 1);
    }
}
