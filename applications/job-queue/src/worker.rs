//! The worker: claims jobs, runs handlers with bounded concurrency, renews leases, reaps expired
//! leases, and shuts down gracefully. Delivery is **at least once**: see `ARCHITECTURE.md`.

use crate::job::{Job, JobError};
use crate::metrics::WorkerMetrics;
use crate::retry::RetryPolicy;
use crate::store::Store;
use serde_json::Value;
use sqlx::postgres::PgListener;
use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;
use tracing::Instrument;
use uuid::Uuid;

/// What a handler returns.
pub type HandlerFuture = Pin<Box<dyn Future<Output = Result<Value, JobError>> + Send>>;
type HandlerFn = Arc<dyn Fn(JobContext) -> HandlerFuture + Send + Sync>;

/// Input of one attempt.
#[derive(Debug, Clone)]
pub struct JobContext {
    /// Job id: stable across attempts, so it works as an idempotency key for side effects.
    pub id: Uuid,
    /// Handler name.
    pub kind: String,
    /// Handler input.
    pub payload: Value,
    /// 1 for the first attempt.
    pub attempt: i32,
    /// Cancelled on a cancel request, timeout, lost lease or forced shutdown. Cooperative: the
    /// handler should stop soon after; the job timeout is the hard bound.
    pub cancel: CancellationToken,
}

/// Handlers by job kind.
#[derive(Clone, Default)]
pub struct Registry {
    handlers: HashMap<String, HandlerFn>,
}

impl std::fmt::Debug for Registry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_set().entries(self.handlers.keys()).finish()
    }
}

impl Registry {
    /// Registers `f` for `kind`, replacing any previous handler.
    pub fn register<F, Fut>(&mut self, kind: &str, f: F) -> &mut Self
    where
        F: Fn(JobContext) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<Value, JobError>> + Send + 'static,
    {
        self.handlers
            .insert(kind.to_owned(), Arc::new(move |ctx| Box::pin(f(ctx))));
        self
    }

    fn get(&self, kind: &str) -> Option<HandlerFn> {
        self.handlers.get(kind).cloned()
    }
}

/// Worker settings.
#[derive(Debug, Clone)]
pub struct WorkerConfig {
    /// Unique per process: it owns leases. Reusing a live worker's id breaks fencing.
    pub id: String,
    /// Queues to serve, highest precedence first.
    pub queues: Vec<String>,
    /// Maximum jobs executing at once.
    pub concurrency: usize,
    /// Lease length; renewed every `lease / 3`.
    pub lease: Duration,
    /// Poll interval when no notification arrives (notifications are only hints).
    pub poll_interval: Duration,
    /// How often this worker reaps expired leases.
    pub reap_interval: Duration,
    /// Hard bound on one attempt.
    pub job_timeout: Duration,
    /// Backoff between attempts.
    pub retry: RetryPolicy,
    /// Time for in-flight jobs to finish at shutdown before they are cancelled and released.
    pub shutdown_grace: Duration,
    /// Delete succeeded/cancelled jobs older than this (checked each reap); `None` keeps them.
    pub retention: Option<Duration>,
}

impl WorkerConfig {
    /// Defaults for a worker serving `queues`, with a random id.
    #[must_use]
    pub fn new(queues: &[&str]) -> Self {
        Self {
            id: format!("worker-{}", Uuid::new_v4().simple()),
            queues: queues.iter().map(|&q| q.to_owned()).collect(),
            concurrency: 8,
            lease: Duration::from_secs(30),
            poll_interval: Duration::from_secs(1),
            reap_interval: Duration::from_secs(5),
            job_timeout: Duration::from_secs(300),
            retry: RetryPolicy::default(),
            shutdown_grace: Duration::from_secs(20),
            retention: Some(Duration::from_secs(7 * 86_400)),
        }
    }
}

/// Why a running job's token was cancelled. The first reason wins.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stop {
    CancelRequested,
    LeaseLost,
    Shutdown,
}

#[derive(Debug, Clone)]
struct Running {
    token: CancellationToken,
    reason: Arc<OnceLock<Stop>>,
}

impl Running {
    fn stop(&self, why: Stop) {
        let _ = self.reason.set(why); // already set: an earlier reason stands
        self.token.cancel();
    }
}

/// In-flight attempts by lease id (unique per claim, unlike the job id).
type RunningMap = Arc<Mutex<HashMap<Uuid, Running>>>;

fn lock(m: &RunningMap) -> std::sync::MutexGuard<'_, HashMap<Uuid, Running>> {
    // The map holds no invariants a panicking holder could break.
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Removes the job from the running map however its task ends (including abort).
struct Deregister(RunningMap, Uuid, Arc<WorkerMetrics>);
impl Drop for Deregister {
    fn drop(&mut self) {
        lock(&self.0).remove(&self.1);
        self.2.in_flight.fetch_sub(1, Ordering::Relaxed);
    }
}

/// Aborts the handler task when the attempt is abandoned (timeout, abort at shutdown).
/// Dropping a `JoinHandle` alone would detach the task and let it run on.
struct AbortOnDrop<T>(tokio::task::JoinHandle<T>);
impl<T> Drop for AbortOnDrop<T> {
    fn drop(&mut self) {
        self.0.abort();
    }
}

enum Outcome {
    Finished(Result<Value, JobError>),
    Panicked,
    TimedOut,
}

/// A worker process's engine. Run several (processes or instances) against one database.
#[derive(Debug, Clone)]
pub struct Worker {
    store: Store,
    registry: Arc<Registry>,
    cfg: Arc<WorkerConfig>,
    metrics: Arc<WorkerMetrics>,
    running: RunningMap,
}

impl Worker {
    /// A worker with its own metrics.
    #[must_use]
    pub fn new(store: Store, registry: Registry, cfg: WorkerConfig) -> Self {
        Self {
            store,
            registry: Arc::new(registry),
            cfg: Arc::new(cfg),
            metrics: Arc::default(),
            running: Arc::default(),
        }
    }

    /// Counters, shared with the metrics endpoint.
    #[must_use]
    pub fn metrics(&self) -> Arc<WorkerMetrics> {
        Arc::clone(&self.metrics)
    }

    /// Runs until `shutdown` is cancelled, then drains: stop claiming, let in-flight jobs finish
    /// for up to `shutdown_grace`, cancel the rest, and release whatever is still held.
    pub async fn run(self, shutdown: CancellationToken) {
        let cfg = Arc::clone(&self.cfg);
        let sem = Arc::new(Semaphore::new(cfg.concurrency.max(1)));
        let mut tasks: JoinSet<()> = JoinSet::new();
        let background = CancellationToken::new();
        let heartbeat = tokio::spawn(self.clone().heartbeat_loop(background.clone()));
        let reaper = tokio::spawn(self.clone().reaper_loop(background.clone()));
        let mut listener = self.listen().await;
        tracing::info!(worker = %cfg.id, queues = ?cfg.queues, concurrency = cfg.concurrency, "worker started");

        while !shutdown.is_cancelled() {
            let mut saturated_claim = false;
            for queue in &cfg.queues {
                let free = sem.available_permits();
                if free == 0 {
                    break;
                }
                match self.store.claim(queue, &cfg.id, free, cfg.lease).await {
                    Ok(jobs) => {
                        saturated_claim |= jobs.len() == free;
                        for job in jobs {
                            self.metrics.claimed.fetch_add(1, Ordering::Relaxed);
                            match Arc::clone(&sem).try_acquire_owned() {
                                Ok(permit) => {
                                    let span = tracing::info_span!("job", id = %job.id, kind = %job.kind, attempt = job.attempts);
                                    tasks.spawn(self.clone().run_job(job, permit).instrument(span));
                                }
                                // Unreachable: only this loop takes permits, and it claimed at most `free`.
                                Err(_) => self.write_release(&job).await,
                            }
                        }
                    }
                    Err(e) => {
                        self.metrics.db_errors.fetch_add(1, Ordering::Relaxed);
                        tracing::warn!(error = %e, "claim failed");
                    }
                }
            }
            // More work is probably waiting if a claim filled every free slot: claim again as soon
            // as a slot frees up, without waiting for the poll interval.
            let poll = if saturated_claim {
                Duration::ZERO
            } else {
                cfg.poll_interval
            };
            tokio::select! {
                () = shutdown.cancelled() => {}
                Some(r) = tasks.join_next(), if !tasks.is_empty() => {
                    if let Err(e) = r { tracing::error!(error = %e, "job task failed"); }
                }
                () = notified(&mut listener, cfg.poll_interval), if !saturated_claim => {}
                () = tokio::time::sleep(poll), if !saturated_claim || sem.available_permits() > 0 => {}
            }
        }

        tracing::info!(in_flight = tasks.len(), "shutdown: draining");
        let drained = tokio::time::timeout(cfg.shutdown_grace, async {
            while tasks.join_next().await.is_some() {}
        })
        .await
        .is_ok();
        if !drained {
            let stragglers: Vec<Running> = lock(&self.running).values().cloned().collect();
            tracing::warn!(jobs = stragglers.len(), "grace period over: cancelling");
            for r in &stragglers {
                r.stop(Stop::Shutdown);
            }
            // Cooperative handlers release their job themselves; abort the rest.
            if tokio::time::timeout(Duration::from_secs(1), async {
                while tasks.join_next().await.is_some() {}
            })
            .await
            .is_err()
            {
                tasks.shutdown().await;
            }
        }
        background.cancel();
        let _ = heartbeat.await; // the loops end on `background`; a panic there was already logged
        let _ = reaper.await;
        match self.store.release_all(&cfg.id).await {
            Ok(0) => {}
            Ok(n) => {
                self.metrics.released.fetch_add(n, Ordering::Relaxed);
                tracing::warn!(jobs = n, "released unfinished jobs");
            }
            Err(e) => {
                tracing::error!(error = %e, "release failed; leases will expire and the reaper requeues");
            }
        }
        tracing::info!(worker = %cfg.id, "worker stopped");
    }

    async fn listen(&self) -> Option<PgListener> {
        let result = async {
            let mut l = PgListener::connect_with(self.store.pool()).await?;
            l.listen("jobs").await?;
            Ok::<_, sqlx::Error>(l)
        }
        .await;
        result
            .inspect_err(|e| tracing::warn!(error = %e, "LISTEN unavailable; polling only"))
            .ok()
    }

    async fn run_job(self, job: Job, permit: OwnedSemaphorePermit) {
        let _permit = permit;
        let Some(lease) = job.lease_id else {
            // Excluded by a CHECK constraint on running rows.
            tracing::error!(id = %job.id, "claimed job without a lease id");
            return;
        };
        let running = Running {
            token: CancellationToken::new(),
            reason: Arc::new(OnceLock::new()),
        };
        lock(&self.running).insert(lease, running.clone());
        self.metrics.in_flight.fetch_add(1, Ordering::Relaxed);
        let _deregister = Deregister(Arc::clone(&self.running), lease, Arc::clone(&self.metrics));
        let Some(handler) = self.registry.get(&job.kind) else {
            self.write_bury(&job, "no handler registered for this kind")
                .await;
            return;
        };
        let ctx = JobContext {
            id: job.id,
            kind: job.kind.clone(),
            payload: job.payload.clone(),
            attempt: job.attempts,
            cancel: running.token.clone(),
        };
        let started = Instant::now();
        // A separate task isolates panics (they surface as a JoinError) and can be aborted.
        let mut inner = AbortOnDrop(tokio::spawn(handler(ctx)));
        let outcome = tokio::select! {
            r = &mut inner.0 => match r {
                Ok(result) => Outcome::Finished(result),
                Err(_) => Outcome::Panicked,
            },
            () = tokio::time::sleep(self.cfg.job_timeout) => {
                running.token.cancel();
                Outcome::TimedOut
            }
        };
        drop(inner);
        self.metrics.observe(started.elapsed());

        match (running.reason.get().copied(), outcome) {
            // Another worker may own the job now: write nothing.
            (Some(Stop::LeaseLost), _) => {
                self.metrics.lease_lost.fetch_add(1, Ordering::Relaxed);
                tracing::warn!(id = %job.id, "lease lost; result discarded");
            }
            // Finished work is recorded even if a cancel or shutdown arrived meanwhile.
            (_, Outcome::Finished(Ok(value))) => self.write_complete(&job, &value).await,
            (Some(Stop::CancelRequested), _) => self.write_cancelled(&job).await,
            (Some(Stop::Shutdown), _) => self.write_release(&job).await,
            (None, Outcome::Finished(Err(JobError::Permanent(msg)))) => {
                self.write_bury(&job, &msg).await;
            }
            (None, Outcome::Finished(Err(JobError::Retryable(msg)))) => {
                self.write_retry(&job, &msg).await;
            }
            (None, Outcome::Panicked) => {
                self.metrics.panics.fetch_add(1, Ordering::Relaxed);
                self.write_retry(&job, "handler panicked").await;
            }
            (None, Outcome::TimedOut) => {
                self.metrics.timeouts.fetch_add(1, Ordering::Relaxed);
                let msg = format!("timed out after {:?}", self.cfg.job_timeout);
                self.write_retry(&job, &msg).await;
            }
        }
    }

    /// Retries a fenced result write a few times: a lost write leaves the job `running` until its
    /// lease expires and it runs again. `Ok(false)` (fenced) is final and not retried.
    async fn write<F, Fut>(&self, what: &str, id: Uuid, mut f: F) -> bool
    where
        F: FnMut() -> Fut,
        Fut: Future<Output = Result<bool, sqlx::Error>>,
    {
        for delay_ms in [100, 400, 1600, 0] {
            match f().await {
                Ok(true) => return true,
                Ok(false) => {
                    self.metrics.fenced_writes.fetch_add(1, Ordering::Relaxed);
                    tracing::warn!(%id, what, "write fenced: another worker owns the job now");
                    return false;
                }
                Err(e) => {
                    self.metrics.db_errors.fetch_add(1, Ordering::Relaxed);
                    tracing::warn!(%id, what, error = %e, "result write failed");
                    if delay_ms == 0 {
                        return false;
                    }
                    tokio::time::sleep(Duration::from_millis(delay_ms)).await;
                }
            }
        }
        false
    }

    // `lease_id` is always set on claimed jobs (CHECK constraint; checked in `run_job`). The nil
    // fallback can never match a real token (gen_random_uuid), so a write with it is only fenced.
    async fn write_complete(&self, job: &Job, value: &Value) {
        let lease = job.lease_id.unwrap_or_default();
        if self
            .write("complete", job.id, || {
                self.store.complete(job.id, lease, value)
            })
            .await
        {
            self.metrics.succeeded.fetch_add(1, Ordering::Relaxed);
            tracing::info!(id = %job.id, kind = %job.kind, attempt = job.attempts, "job succeeded");
        }
    }

    async fn write_retry(&self, job: &Job, msg: &str) {
        if job.attempts >= job.max_attempts {
            let dead = format!("attempts exhausted ({}): {msg}", job.attempts);
            return self.write_bury(job, &dead).await;
        }
        let lease = job.lease_id.unwrap_or_default();
        let attempt = u32::try_from(job.attempts).unwrap_or(1);
        let delay = self.cfg.retry.delay(attempt, job.id);
        if self
            .write("retry", job.id, || {
                self.store.retry_later(job.id, lease, msg, delay)
            })
            .await
        {
            self.metrics.retried.fetch_add(1, Ordering::Relaxed);
            tracing::warn!(id = %job.id, kind = %job.kind, attempt = job.attempts, ?delay, error = msg, "attempt failed; will retry");
        }
    }

    async fn write_bury(&self, job: &Job, msg: &str) {
        let lease = job.lease_id.unwrap_or_default();
        if self
            .write("bury", job.id, || self.store.bury(job.id, lease, msg))
            .await
        {
            self.metrics.dead.fetch_add(1, Ordering::Relaxed);
            tracing::error!(id = %job.id, kind = %job.kind, attempt = job.attempts, error = msg, "job dead-lettered");
        }
    }

    async fn write_cancelled(&self, job: &Job) {
        let lease = job.lease_id.unwrap_or_default();
        if self
            .write("cancel", job.id, || {
                self.store.mark_cancelled(job.id, lease)
            })
            .await
        {
            self.metrics.cancelled.fetch_add(1, Ordering::Relaxed);
            tracing::info!(id = %job.id, "job cancelled");
        }
    }

    async fn write_release(&self, job: &Job) {
        let lease = job.lease_id.unwrap_or_default();
        if self
            .write("release", job.id, || self.store.release(job.id, lease))
            .await
        {
            self.metrics.released.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// Renews leases every `lease / 3`; relays cancel requests and lost leases to the handlers.
    /// If renewal keeps failing for a whole lease, it stops its own jobs: by then the reaper may
    /// have given them to another worker (self-fencing narrows the duplicate window).
    async fn heartbeat_loop(self, stop: CancellationToken) {
        let every = self.cfg.lease / 3;
        let mut last_ok = Instant::now();
        loop {
            tokio::select! {
                () = stop.cancelled() => return,
                () = tokio::time::sleep(every) => {}
            }
            let leases: Vec<Uuid> = lock(&self.running).keys().copied().collect();
            match self.store.heartbeat(&leases, self.cfg.lease).await {
                Ok(owned) => {
                    last_ok = Instant::now();
                    let cancel: HashSet<Uuid> = owned
                        .iter()
                        .filter(|(_, c)| *c)
                        .map(|(id, _)| *id)
                        .collect();
                    let owned: HashSet<Uuid> = owned.into_iter().map(|(id, _)| id).collect();
                    for (lease, r) in lock(&self.running).iter() {
                        if cancel.contains(lease) {
                            r.stop(Stop::CancelRequested);
                        } else if leases.contains(lease) && !owned.contains(lease) {
                            // Only leases that were in the query: newer claims weren't asked about.
                            r.stop(Stop::LeaseLost);
                        }
                    }
                }
                Err(e) => {
                    self.metrics.db_errors.fetch_add(1, Ordering::Relaxed);
                    tracing::warn!(error = %e, "heartbeat failed");
                    if last_ok.elapsed() >= self.cfg.lease {
                        for r in lock(&self.running).values() {
                            r.stop(Stop::LeaseLost);
                        }
                    }
                }
            }
        }
    }

    async fn reaper_loop(self, stop: CancellationToken) {
        loop {
            tokio::select! {
                () = stop.cancelled() => return,
                () = tokio::time::sleep(self.cfg.reap_interval) => {}
            }
            match self.store.reap_expired().await {
                Ok(reaped) => {
                    for r in &reaped {
                        tracing::warn!(id = %r.id, worker = %r.worker, status = r.status.as_str(), "expired lease reaped");
                    }
                    self.metrics.reaped.fetch_add(
                        u64::try_from(reaped.len()).unwrap_or(u64::MAX),
                        Ordering::Relaxed,
                    );
                }
                Err(e) => {
                    self.metrics.db_errors.fetch_add(1, Ordering::Relaxed);
                    tracing::warn!(error = %e, "reap failed");
                }
            }
            if let Some(age) = self.cfg.retention {
                match self.store.purge_finished(age, 1000).await {
                    Ok(0) => {}
                    Ok(n) => tracing::info!(jobs = n, "purged old finished jobs"),
                    Err(e) => tracing::warn!(error = %e, "purge failed"),
                }
            }
        }
    }
}

/// Resolves on a notification. Without a listener (or after an error) it waits one poll interval,
/// so the select loop never spins. Losing a notification when this future is dropped only adds
/// latency: workers poll anyway.
async fn notified(listener: &mut Option<PgListener>, fallback: Duration) {
    match listener {
        Some(l) => {
            if let Err(e) = l.recv().await {
                tracing::warn!(error = %e, "LISTEN connection error");
                tokio::time::sleep(fallback).await;
            }
        }
        None => std::future::pending().await,
    }
}
