//! In-process background job processor.
//!
//! ```text
//! submit ──► bounded queue ──► dispatcher ──► [semaphore: N permits] ──► handler(job)
//!                │ full → QueueFull (caller decides)         │ Retryable error
//!                                                            ▼
//!                                      backoff (exp + jitter, permit released) ──► retry
//!                                                            │ attempts exhausted / Permanent
//!                                                            ▼
//!                                                       dead letters
//! ```
//!
//! Delivery semantics: **at-least-once per attempt within this process**; a job may run more than
//! once (retries after a timeout whose handler already had side effects), so handlers must be
//! idempotent. Nothing is persisted: jobs queued or running when the process dies are lost.
//! (Persistence and multi-process workers are the subject of the distributed job system.)

use std::collections::HashMap;
use std::future::Future;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use thiserror::Error;
use tokio::sync::{Semaphore, mpsc};
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;

/// Job identifier.
pub type JobId = u64;

/// A unit of work.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Job {
    /// Assigned on submit.
    pub id: JobId,
    /// Handler-defined kind, e.g. `"send-email"`.
    pub kind: String,
    /// Handler-defined payload.
    pub payload: String,
    /// 1-based attempt number, set before each call.
    pub attempt: u32,
}

/// How a handler failed.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum Failure {
    /// Worth retrying (timeouts, 503s, ...).
    #[error("retryable: {0}")]
    Retryable(String),
    /// Retrying won't help (invalid payload, 404, ...).
    #[error("permanent: {0}")]
    Permanent(String),
}

/// Current state of a job.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    /// Waiting in the queue.
    Queued,
    /// Handler running.
    Running {
        /// Attempt number.
        attempt: u32,
    },
    /// Waiting before the next attempt.
    Backoff {
        /// Next attempt number.
        next_attempt: u32,
    },
    /// Done.
    Succeeded {
        /// Attempts used.
        attempts: u32,
    },
    /// Moved to the dead-letter list.
    Dead {
        /// Attempts used.
        attempts: u32,
        /// Last error.
        error: String,
    },
    /// Cancelled before completion.
    Cancelled,
}

/// Retry policy: delay before attempt n+1 is `min(base · 2^(n-1), max)` with full jitter
/// (a uniformly random fraction of it), which spreads retries of many failing jobs apart.
#[derive(Debug, Clone, Copy)]
pub struct RetryPolicy {
    /// Total attempts including the first.
    pub max_attempts: u32,
    /// First backoff.
    pub base: Duration,
    /// Cap.
    pub max: Duration,
}

impl RetryPolicy {
    /// Backoff before attempt `next` (≥ 2), jittered with `rand01` in [0, 1).
    #[must_use]
    pub fn delay(&self, next: u32, rand01: f64) -> Duration {
        let exp = self
            .base
            .saturating_mul(1u32 << (next.saturating_sub(2)).min(20));
        exp.min(self.max).mul_f64(rand01.clamp(0.0, 1.0))
    }
}

/// Processor configuration.
#[derive(Debug, Clone, Copy)]
pub struct Config {
    /// Queue capacity (backpressure point).
    pub queue_capacity: usize,
    /// Jobs running at once.
    pub concurrency: usize,
    /// Per-attempt timeout; a timeout counts as retryable.
    pub attempt_timeout: Duration,
    /// Retries.
    pub retry: RetryPolicy,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            queue_capacity: 1024,
            concurrency: 8,
            attempt_timeout: Duration::from_secs(30),
            retry: RetryPolicy {
                max_attempts: 5,
                base: Duration::from_millis(200),
                max: Duration::from_secs(30),
            },
        }
    }
}

/// Submission errors.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum SubmitError {
    /// Queue at capacity.
    #[error("queue full")]
    QueueFull,
    /// Processor shutting down.
    #[error("processor is shutting down")]
    Closed,
}

/// Counters.
#[derive(Debug, Default)]
pub struct Metrics {
    /// Accepted submissions.
    pub submitted: AtomicU64,
    /// Handler calls.
    pub attempts: AtomicU64,
    /// Successful jobs.
    pub succeeded: AtomicU64,
    /// Jobs moved to dead letters.
    pub dead: AtomicU64,
    /// Rejected because the queue was full.
    pub rejected: AtomicU64,
}

#[derive(Debug, Default)]
struct State {
    status: HashMap<JobId, Status>,
    tokens: HashMap<JobId, CancellationToken>,
    idempotency: HashMap<String, JobId>,
    dead: Vec<(Job, String)>,
}

/// Handle used to submit and inspect jobs. Cheap to clone.
#[derive(Debug, Clone)]
pub struct Processor {
    tx: mpsc::Sender<Job>,
    state: Arc<Mutex<State>>,
    next_id: Arc<AtomicU64>,
    /// Graceful stop: no new jobs, drain the queue.
    closing: CancellationToken,
    /// Hard stop: cancel everything (also the parent of every job token).
    shutdown: CancellationToken,
    /// Counters (relaxed atomics: statistics, no ordering needed).
    pub metrics: Arc<Metrics>,
}

/// Lets [`Processor::shutdown`] wait for the dispatcher.
#[derive(Debug)]
pub struct Runner(tokio::task::JoinHandle<()>);

fn lock(s: &Mutex<State>) -> std::sync::MutexGuard<'_, State> {
    // Poisoning only happens if a panic occurred while holding the lock; the maps stay usable.
    s.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Small deterministic xorshift for jitter: no external RNG needed, and tests are reproducible.
fn jitter(seed: u64) -> f64 {
    let mut x = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    #[expect(clippy::cast_precision_loss, reason = "53-bit fraction")]
    let f = (x >> 11) as f64 / (1u64 << 53) as f64;
    f
}

impl Processor {
    /// Starts the dispatcher on the current Tokio runtime.
    pub fn start<H, Fut>(cfg: Config, handler: H) -> (Self, Runner)
    where
        H: Fn(Job) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<(), Failure>> + Send + 'static,
    {
        let (tx, rx) = mpsc::channel(cfg.queue_capacity);
        let p = Self {
            tx,
            state: Arc::default(),
            next_id: Arc::new(AtomicU64::new(1)),
            closing: CancellationToken::new(),
            shutdown: CancellationToken::new(),
            metrics: Arc::default(),
        };
        let runner = Runner(tokio::spawn(dispatch(
            cfg,
            Arc::new(handler),
            rx,
            p.clone(),
        )));
        (p, runner)
    }

    /// Submits without waiting. An `idempotency_key` seen before returns the earlier job's id
    /// instead of enqueuing a duplicate.
    ///
    /// # Errors
    /// [`SubmitError::QueueFull`] (backpressure: retry later or shed load) or [`SubmitError::Closed`].
    pub fn submit(
        &self,
        kind: &str,
        payload: &str,
        idempotency_key: Option<&str>,
    ) -> Result<JobId, SubmitError> {
        if self.closing.is_cancelled() {
            return Err(SubmitError::Closed);
        }
        let mut st = lock(&self.state);
        if let Some(id) = idempotency_key.and_then(|k| st.idempotency.get(k)) {
            return Ok(*id);
        }
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let job = Job {
            id,
            kind: kind.to_owned(),
            payload: payload.to_owned(),
            attempt: 0,
        };
        // try_send under the state lock keeps "registered" and "enqueued" consistent; it never blocks.
        match self.tx.try_send(job) {
            Ok(()) => {}
            Err(mpsc::error::TrySendError::Full(_)) => {
                self.metrics.rejected.fetch_add(1, Ordering::Relaxed);
                return Err(SubmitError::QueueFull);
            }
            Err(mpsc::error::TrySendError::Closed(_)) => return Err(SubmitError::Closed),
        }
        st.status.insert(id, Status::Queued);
        st.tokens.insert(id, self.shutdown.child_token());
        if let Some(k) = idempotency_key {
            st.idempotency.insert(k.to_owned(), id);
        }
        self.metrics.submitted.fetch_add(1, Ordering::Relaxed);
        Ok(id)
    }

    /// Current status.
    #[must_use]
    pub fn status(&self, id: JobId) -> Option<Status> {
        lock(&self.state).status.get(&id).cloned()
    }

    /// Requests cancellation. A queued job is skipped; a running or backing-off job is
    /// interrupted at its next `.await` (the handler future is dropped, so handlers must tolerate
    /// cancellation). Returns false if the job is unknown or already finished.
    pub fn cancel(&self, id: JobId) -> bool {
        let st = lock(&self.state);
        let finished = matches!(
            st.status.get(&id),
            None | Some(Status::Succeeded { .. } | Status::Dead { .. } | Status::Cancelled)
        );
        if let (false, Some(t)) = (finished, st.tokens.get(&id)) {
            t.cancel();
            return true;
        }
        false
    }

    /// Dead-lettered jobs with their last error.
    #[must_use]
    pub fn dead_letters(&self) -> Vec<(Job, String)> {
        lock(&self.state).dead.clone()
    }

    /// Re-submits a dead-lettered job (fresh attempts). Returns its new id.
    ///
    /// # Errors
    /// As [`Processor::submit`]; `Ok(None)` if `id` is not dead-lettered.
    pub fn requeue_dead(&self, id: JobId) -> Result<Option<JobId>, SubmitError> {
        let job = {
            let mut st = lock(&self.state);
            let Some(pos) = st.dead.iter().position(|(j, _)| j.id == id) else {
                return Ok(None);
            };
            st.dead.remove(pos).0
        };
        self.submit(&job.kind, &job.payload, None).map(Some)
    }

    /// Stops accepting jobs, lets queued and running jobs finish for up to `grace`, then cancels
    /// the rest. Returns true if everything finished in time.
    pub async fn shutdown(self, runner: Runner, grace: Duration) -> bool {
        // The dispatcher and running jobs hold `Processor` clones (and so `Sender`s), so dropping
        // our sender would never close the channel: signal explicitly instead.
        self.closing.cancel();
        let shutdown = self.shutdown.clone();
        let mut handle = runner.0;
        let drained = tokio::time::timeout(grace, &mut handle).await.is_ok();
        if !drained {
            shutdown.cancel(); // cancels every job token (children)
            let _ = handle.await; // dispatcher exits promptly once jobs observe cancellation
        }
        drained
    }

    fn set(&self, id: JobId, s: Status) {
        let mut st = lock(&self.state);
        if matches!(
            s,
            Status::Succeeded { .. } | Status::Dead { .. } | Status::Cancelled
        ) {
            st.tokens.remove(&id);
        }
        st.status.insert(id, s);
    }

    fn token(&self, id: JobId) -> CancellationToken {
        lock(&self.state)
            .tokens
            .get(&id)
            .cloned()
            .unwrap_or_else(|| self.shutdown.child_token())
    }
}

async fn dispatch<H, Fut>(cfg: Config, handler: Arc<H>, mut rx: mpsc::Receiver<Job>, p: Processor)
where
    H: Fn(Job) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Result<(), Failure>> + Send + 'static,
{
    let permits = Arc::new(Semaphore::new(cfg.concurrency));
    let mut running = JoinSet::new();
    let mut closed = false;
    loop {
        let job = tokio::select! {
            biased;
            () = p.shutdown.cancelled() => break,
            () = p.closing.cancelled(), if !closed => {
                // Refuse new sends; `recv` still yields what is buffered, then `None`.
                rx.close();
                closed = true;
                continue;
            }
            Some(_) = running.join_next(), if !running.is_empty() => continue,
            job = rx.recv() => match job { Some(j) => j, None => break },
        };
        if p.token(job.id).is_cancelled() {
            p.set(job.id, Status::Cancelled); // cancelled while queued: skip without a permit
            continue;
        }
        let (handler, permits, p) = (Arc::clone(&handler), Arc::clone(&permits), p.clone());
        running.spawn(run_job(cfg, handler, permits, p, job));
    }
    rx.close();
    // Jobs still queued at this point (shutdown) are marked cancelled.
    while let Ok(job) = rx.try_recv() {
        p.set(job.id, Status::Cancelled);
    }
    while running.join_next().await.is_some() {}
}

async fn run_job<H, Fut>(
    cfg: Config,
    handler: Arc<H>,
    permits: Arc<Semaphore>,
    p: Processor,
    mut job: Job,
) where
    H: Fn(Job) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Result<(), Failure>> + Send + 'static,
{
    let token = p.token(job.id);
    let id = job.id;
    let outcome = token
        .run_until_cancelled(async {
            let mut last_err = String::new();
            for attempt in 1..=cfg.retry.max_attempts {
                if attempt > 1 {
                    p.set(
                        id,
                        Status::Backoff {
                            next_attempt: attempt,
                        },
                    );
                    // No permit held while sleeping: backing-off jobs don't block healthy ones.
                    tokio::time::sleep(
                        cfg.retry
                            .delay(attempt, jitter(id ^ u64::from(attempt) << 32)),
                    )
                    .await;
                }
                let Ok(_permit) = permits.acquire().await else {
                    return Err((attempt, "semaphore closed".to_owned()));
                };
                job.attempt = attempt;
                p.set(id, Status::Running { attempt });
                p.metrics.attempts.fetch_add(1, Ordering::Relaxed);
                match tokio::time::timeout(cfg.attempt_timeout, handler(job.clone())).await {
                    Ok(Ok(())) => return Ok(attempt),
                    Ok(Err(Failure::Permanent(e))) => return Err((attempt, e)),
                    Ok(Err(Failure::Retryable(e))) => last_err = e,
                    Err(_) => {
                        last_err = format!("attempt timed out after {:?}", cfg.attempt_timeout);
                    }
                }
            }
            Err((cfg.retry.max_attempts, last_err))
        })
        .await;
    match outcome {
        None => p.set(id, Status::Cancelled),
        Some(Ok(attempts)) => {
            p.metrics.succeeded.fetch_add(1, Ordering::Relaxed);
            p.set(id, Status::Succeeded { attempts });
        }
        Some(Err((attempts, error))) => {
            p.metrics.dead.fetch_add(1, Ordering::Relaxed);
            lock(&p.state).dead.push((job, error.clone()));
            p.set(id, Status::Dead { attempts, error });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_grows_caps_and_jitters() {
        let r = RetryPolicy {
            max_attempts: 10,
            base: Duration::from_millis(100),
            max: Duration::from_secs(1),
        };
        assert_eq!(r.delay(2, 1.0), Duration::from_millis(100));
        assert_eq!(r.delay(3, 1.0), Duration::from_millis(200));
        assert_eq!(r.delay(5, 1.0), Duration::from_millis(800));
        assert_eq!(r.delay(6, 1.0), Duration::from_secs(1), "capped");
        assert_eq!(r.delay(60, 1.0), Duration::from_secs(1), "no overflow");
        assert_eq!(r.delay(3, 0.5), Duration::from_millis(100));
        let samples: Vec<f64> = (0..1000).map(jitter).collect();
        assert!(samples.iter().all(|x| (0.0..1.0).contains(x)));
        let mean = samples.iter().sum::<f64>() / 1000.0;
        assert!((0.4..0.6).contains(&mean), "{mean}");
    }
}
