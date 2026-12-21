//! An async job scheduler on Tokio.
//!
//! **Timing.** One driver task keeps a min-heap of `(due, generation, job)` and sleeps until the
//! earliest entry or until woken by `add`/`remove`. Removing a job only bumps its generation;
//! stale heap entries are skipped when popped (lazy deletion): O(log n) per operation.
//!
//! **Clocks.** Due times are Tokio `Instant`s (monotonic). Cron needs wall time, which is derived
//! as `wall_at_start + elapsed`, so tests can drive cron with Tokio's paused clock. Consequence:
//! wall-clock corrections (NTP steps, manual changes) after start are not followed. All cron
//! evaluation is in UTC, so there are no DST gaps or repeats.
//!
//! **Missed runs.** If the driver wakes late (process suspended, overloaded runtime), a job runs
//! once and its next time is computed from *now*: missed runs are coalesced, not replayed.
//!
//! **Overlap.** Per job: `Skip` (default; don't start while the previous run is active) or
//! `Parallel(n)`. A global semaphore caps concurrently running jobs.

pub mod cron;

pub use cron::{Cron, CronError};
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use tokio::sync::{Notify, Semaphore};
use tokio::task::JoinSet;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

/// Error a job may return.
pub type JobError = Box<dyn std::error::Error + Send + Sync>;
type JobFuture = Pin<Box<dyn Future<Output = Result<(), JobError>> + Send>>;
type JobFn = Arc<dyn Fn() -> JobFuture + Send + Sync>;

/// When a job runs.
#[derive(Debug, Clone)]
pub enum Schedule {
    /// Once, after this delay.
    Once(Duration),
    /// Repeatedly; the first run is one interval after `add`.
    Every(Duration),
    /// At matching minutes (UTC).
    Cron(Cron),
}

/// What to do when a run is due while the previous one is still running.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Overlap {
    /// Skip this run (counted in [`JobStats::skipped`]).
    Skip,
    /// Allow up to `n` concurrent runs of this job.
    Parallel(usize),
}

/// Job definition.
#[derive(Debug, Clone)]
pub struct JobSpec {
    /// Name, for stats.
    pub name: String,
    /// Timing.
    pub schedule: Schedule,
    /// Overlap policy.
    pub overlap: Overlap,
    /// A run taking longer is cancelled and counted as failed.
    pub timeout: Duration,
}

impl JobSpec {
    /// A spec with `Skip` overlap and a 60 s timeout.
    pub fn new(name: impl Into<String>, schedule: Schedule) -> Self {
        Self {
            name: name.into(),
            schedule,
            overlap: Overlap::Skip,
            timeout: Duration::from_secs(60),
        }
    }
}

/// Job identifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct JobId(u64);

/// Counters for one job.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct JobStats {
    /// Runs started.
    pub started: u64,
    /// Runs that returned `Ok`.
    pub succeeded: u64,
    /// Runs that returned `Err`, panicked or timed out.
    pub failed: u64,
    /// Runs skipped by the overlap policy.
    pub skipped: u64,
    /// Due times that were missed and coalesced into one run.
    pub coalesced: u64,
    /// Message of the most recent failure.
    pub last_error: Option<String>,
}

#[derive(Debug)]
struct JobState {
    spec: JobSpec,
    generation: u64,
    running: Arc<AtomicUsize>,
    stats: Arc<Mutex<JobStats>>,
}

struct Inner {
    heap: BinaryHeap<Reverse<(Instant, u64, JobId)>>,
    jobs: HashMap<JobId, (JobState, JobFn)>,
    /// Kept after a job finishes or is removed, so its outcome stays observable.
    stats: HashMap<JobId, Arc<Mutex<JobStats>>>,
}

/// Errors from [`Scheduler::add`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ScheduleError {
    /// `Every(0)` or `Parallel(0)`.
    #[error("interval and parallelism must be greater than zero")]
    Zero,
    /// The cron expression never fires.
    #[error("cron expression never matches")]
    NeverFires,
    /// `shutdown` was called.
    #[error("scheduler is shutting down")]
    ShuttingDown,
}

struct Shared {
    inner: Mutex<Inner>, // never held across .await
    wake: Notify,
    stop: CancellationToken,
    permits: Arc<Semaphore>,
    next_id: AtomicU64,
    start: Instant,
    wall_at_start: i64,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Shared {
    fn wall_now(&self) -> i64 {
        self.wall_at_start + i64::try_from(self.start.elapsed().as_secs()).unwrap_or(i64::MAX)
    }

    /// Next due instant strictly after `now`, or `None` when the job is finished.
    fn next_due(&self, schedule: &Schedule, now: Instant) -> Option<Instant> {
        match schedule {
            Schedule::Once(_) => None,
            Schedule::Every(d) => Some(now + *d),
            Schedule::Cron(c) => {
                let wall = self.wall_now();
                let next = c.next_after(wall)?;
                Some(now + Duration::from_secs(u64::try_from(next - wall).unwrap_or(0)))
            }
        }
    }
}

/// The scheduler. Dropping it without [`Scheduler::shutdown`] stops the driver but does not
/// wait for running jobs.
pub struct Scheduler {
    shared: Arc<Shared>,
    driver: tokio::task::JoinHandle<JoinSet<()>>,
}

impl std::fmt::Debug for Scheduler {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Scheduler")
            .field("jobs", &lock(&self.shared.inner).jobs.len())
            .finish_non_exhaustive()
    }
}

impl Scheduler {
    /// Starts the driver. `wall_now` is the current Unix time in seconds (for cron);
    /// `max_concurrent` caps running jobs across all jobs.
    #[must_use]
    pub fn start(wall_now: i64, max_concurrent: usize) -> Self {
        let shared = Arc::new(Shared {
            inner: Mutex::new(Inner {
                heap: BinaryHeap::new(),
                jobs: HashMap::new(),
                stats: HashMap::new(),
            }),
            wake: Notify::new(),
            stop: CancellationToken::new(),
            permits: Arc::new(Semaphore::new(max_concurrent.max(1))),
            next_id: AtomicU64::new(0),
            start: Instant::now(),
            wall_at_start: wall_now,
        });
        let driver = tokio::spawn(drive(Arc::clone(&shared)));
        Self { shared, driver }
    }

    /// Registers a job.
    ///
    /// # Errors
    /// [`ScheduleError`].
    pub fn add<F, Fut>(&self, spec: JobSpec, job: F) -> Result<JobId, ScheduleError>
    where
        F: Fn() -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<(), JobError>> + Send + 'static,
    {
        if self.shared.stop.is_cancelled() {
            return Err(ScheduleError::ShuttingDown);
        }
        if matches!(spec.schedule, Schedule::Every(d) if d.is_zero())
            || spec.overlap == Overlap::Parallel(0)
        {
            return Err(ScheduleError::Zero);
        }
        let now = Instant::now();
        let first = match &spec.schedule {
            Schedule::Once(d) => Some(now + *d),
            s => self.shared.next_due(s, now),
        }
        .ok_or(ScheduleError::NeverFires)?;
        let id = JobId(self.shared.next_id.fetch_add(1, Ordering::Relaxed));
        let job: JobFn = Arc::new(move || Box::pin(job()) as JobFuture);
        let state = JobState {
            spec,
            generation: 0,
            running: Arc::default(),
            stats: Arc::default(),
        };
        {
            let mut inner = lock(&self.shared.inner);
            inner.stats.insert(id, Arc::clone(&state.stats));
            inner.jobs.insert(id, (state, job));
            inner.heap.push(Reverse((first, 0, id)));
        }
        self.shared.wake.notify_one();
        Ok(id)
    }

    /// Unschedules a job (a run in progress finishes). Returns whether it existed.
    pub fn remove(&self, id: JobId) -> bool {
        // The heap entry stays and is discarded when popped.
        lock(&self.shared.inner).jobs.remove(&id).is_some()
    }

    /// Counters for a job, including finished and removed ones.
    #[must_use]
    pub fn stats(&self, id: JobId) -> Option<JobStats> {
        let stats = lock(&self.shared.inner).stats.get(&id).map(Arc::clone)?;
        let snapshot = lock(&stats).clone();
        Some(snapshot)
    }

    /// Whether a job is still scheduled.
    #[must_use]
    pub fn is_scheduled(&self, id: JobId) -> bool {
        lock(&self.shared.inner).jobs.contains_key(&id)
    }

    /// Stops scheduling, then waits up to `grace` for running jobs; still-running jobs are
    /// aborted after that. Returns true if all finished in time.
    pub async fn shutdown(self, grace: Duration) -> bool {
        self.shared.stop.cancel();
        let Ok(mut running) = self.driver.await else {
            return false;
        };
        let drained = tokio::time::timeout(grace, async {
            while running.join_next().await.is_some() {}
        })
        .await
        .is_ok();
        running.abort_all();
        drained
    }
}

async fn drive(shared: Arc<Shared>) -> JoinSet<()> {
    let mut running = JoinSet::new();
    loop {
        // Reap finished runs so the set doesn't grow.
        while running.try_join_next().is_some() {}
        let next = lock(&shared.inner)
            .heap
            .peek()
            .map(|Reverse((due, _, _))| *due);
        tokio::select! {
            () = shared.stop.cancelled() => return running,
            () = shared.wake.notified() => continue,
            () = async {
                match next {
                    Some(due) => tokio::time::sleep_until(due).await,
                    None => std::future::pending().await,
                }
            } => {}
        }
        let now = Instant::now();
        loop {
            let mut inner = lock(&shared.inner);
            let Some(&Reverse((due, generation, id))) = inner.heap.peek() else {
                break;
            };
            if due > now {
                break;
            }
            inner.heap.pop();
            let Some((state, job)) = inner.jobs.get_mut(&id) else {
                continue;
            }; // removed
            if state.generation != generation {
                continue; // stale entry
            }
            let job = Arc::clone(job);
            let (spec, running_count, stats) = (
                state.spec.clone(),
                Arc::clone(&state.running),
                Arc::clone(&state.stats),
            );
            // Schedule the next run before starting this one; coalesce missed due times.
            match shared.next_due(&spec.schedule, now) {
                Some(next) => {
                    state.generation += 1;
                    let g = state.generation;
                    inner.heap.push(Reverse((next, g, id)));
                    if let Schedule::Every(d) = spec.schedule {
                        let missed = (now - due).as_nanos() / d.as_nanos().max(1);
                        lock(&stats).coalesced += u64::try_from(missed).unwrap_or(u64::MAX);
                    }
                }
                None => {
                    inner.jobs.remove(&id); // one-shot (or cron with no future match): done
                }
            }
            drop(inner);
            let limit = match spec.overlap {
                Overlap::Skip => 1,
                Overlap::Parallel(n) => n,
            };
            if running_count.load(Ordering::SeqCst) >= limit {
                lock(&stats).skipped += 1;
                continue;
            }
            running_count.fetch_add(1, Ordering::SeqCst);
            lock(&stats).started += 1;
            let permits = Arc::clone(&shared.permits);
            running.spawn(async move {
                // Decrement even if this task is aborted at shutdown.
                struct Running(Arc<AtomicUsize>);
                impl Drop for Running {
                    fn drop(&mut self) {
                        self.0.fetch_sub(1, Ordering::SeqCst);
                    }
                }
                let _running = Running(running_count);
                let Ok(_permit) = permits.acquire_owned().await else {
                    return;
                };
                // Spawned so a panic is contained and reported as a failure.
                let run = tokio::spawn(job());
                let abort = run.abort_handle();
                // Dropping a JoinHandle only detaches the task. If this wrapper is aborted
                // (shutdown after the grace period), the guard aborts the job itself too.
                struct AbortOnDrop(tokio::task::AbortHandle);
                impl Drop for AbortOnDrop {
                    fn drop(&mut self) {
                        self.0.abort(); // no-op if the job already finished
                    }
                }
                let _abort_on_drop = AbortOnDrop(abort.clone());
                let outcome = match tokio::time::timeout(spec.timeout, run).await {
                    Ok(Ok(Ok(()))) => Ok(()),
                    Ok(Ok(Err(e))) => Err(e.to_string()),
                    Ok(Err(join)) => Err(if join.is_panic() {
                        "job panicked".to_owned()
                    } else {
                        "job cancelled".to_owned()
                    }),
                    Err(_) => {
                        abort.abort();
                        Err(format!("timed out after {:?}", spec.timeout))
                    }
                };
                let mut s = lock(&stats);
                match outcome {
                    Ok(()) => s.succeeded += 1,
                    Err(e) => {
                        s.failed += 1;
                        s.last_error = Some(e);
                    }
                }
            });
        }
    }
}
