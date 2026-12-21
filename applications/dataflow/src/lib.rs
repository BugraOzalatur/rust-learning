//! A parallel, staged data pipeline on std threads and bounded channels.
//!
//! ```text
//! source ─▶ [chan] ─▶ dispatcher ─▶ [work chan] ─▶ worker × N ─▶ [results] ─▶ reorder ─▶ [chan] ─▶ next stage / sink
//!                         ▲                                                      │
//!                         └──────────────── window tokens ◀──────────────────────┘
//! ```
//!
//! - **Order:** items get sequence numbers; the reorder thread emits them in input order.
//! - **Bounded memory:** the dispatcher needs a token per item it sends; the reorder thread
//!   returns the token when the item leaves. At most `window` items are inside a stage, so the
//!   reorder buffer can't grow without bound even if one item is very slow.
//! - **Backpressure:** every channel is bounded; a slow sink blocks the stages behind it, all the
//!   way back to the source.
//! - **Fail fast:** the first error (or panic, caught per item) travels downstream in order; the
//!   sink stops reading, dropped channels make every upstream thread exit, and the source stops.
//!   A panic outside the catch (e.g. inside the source iterator) is detected at `join`, so it
//!   can't masquerade as a clean end of input.
//!
//! ```
//! use dataflow::Pipeline;
//! use std::num::ParseIntError;
//! let input = ["1", "2", "x3"].map(|s| Ok::<_, ParseIntError>(s.to_owned()));
//! let (sum, _report) = Pipeline::source(input, 4)
//!     .map("parse", 2, |s| s.trim_start_matches('x').parse::<u64>())
//!     .filter_map("odd", 2, |n| Ok((n % 2 == 1).then_some(n * 10)))
//!     .fold(0, |acc, n| acc + n)
//!     .unwrap();
//! assert_eq!(sum, 40);
//! ```

use std::collections::BTreeMap;
use std::fmt;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, sync_channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use thiserror::Error;

/// Why a pipeline stopped early.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum PipelineError<E> {
    /// A stage function (or the source) returned an error.
    #[error("stage `{stage}` failed: {error}")]
    Stage {
        /// Stage name.
        stage: &'static str,
        /// The error.
        error: E,
    },
    /// A stage function or the source panicked.
    #[error("stage `{stage}` panicked")]
    Panicked {
        /// Stage name.
        stage: &'static str,
    },
}

type Item<T, E> = Result<T, PipelineError<E>>;

#[derive(Debug)]
struct StageStats {
    name: &'static str,
    workers: usize,
    items: AtomicU64,
    busy_ns: AtomicU64,
    blocked_ns: AtomicU64,
}

fn nanos(d: Duration) -> u64 {
    u64::try_from(d.as_nanos()).unwrap_or(u64::MAX)
}

impl StageStats {
    fn new(name: &'static str, workers: usize) -> Arc<Self> {
        Arc::new(Self {
            name,
            workers,
            items: AtomicU64::new(0),
            busy_ns: AtomicU64::new(0),
            blocked_ns: AtomicU64::new(0),
        })
    }
    fn add(counter: &AtomicU64, since: Instant) {
        counter.fetch_add(nanos(since.elapsed()), Ordering::Relaxed);
    }
}

/// Per-stage measurements, available after the pipeline finishes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StageReport {
    /// Stage name.
    pub name: &'static str,
    /// Worker threads.
    pub workers: usize,
    /// Items emitted.
    pub items: u64,
    /// Total time inside the stage function, summed over workers.
    pub busy: Duration,
    /// Time spent waiting to hand items downstream (high = downstream is the bottleneck).
    pub blocked: Duration,
}

/// All stages, source first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report(pub Vec<StageReport>);

impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(
            f,
            "{:<12} {:>7} {:>10} {:>14} {:>14}",
            "stage", "workers", "items", "busy/worker", "blocked"
        )?;
        for s in &self.0 {
            let per = s.busy / u32::try_from(s.workers.max(1)).unwrap_or(u32::MAX);
            writeln!(
                f,
                "{:<12} {:>7} {:>10} {:>14.2?} {:>14.2?}",
                s.name, s.workers, s.items, per, s.blocked
            )?;
        }
        Ok(())
    }
}

/// A pipeline under construction; its last stage's output is `T`.
#[derive(Debug)]
pub struct Pipeline<T, E> {
    rx: Receiver<Item<T, E>>,
    threads: Vec<(&'static str, JoinHandle<()>)>,
    stats: Vec<Arc<StageStats>>,
    cancel: Arc<AtomicBool>,
    capacity: usize,
}

impl<T: Send + 'static, E: Send + 'static> Pipeline<T, E> {
    /// Starts a pipeline from an iterator (run on its own thread). `capacity` bounds every
    /// inter-stage channel. An `Err` item stops the pipeline with that error.
    pub fn source<I>(items: I, capacity: usize) -> Self
    where
        I: IntoIterator<Item = Result<T, E>> + Send + 'static,
    {
        let capacity = capacity.max(1);
        let (tx, rx) = sync_channel(capacity);
        let cancel = Arc::new(AtomicBool::new(false));
        let stats = StageStats::new("source", 1);
        let (c, s) = (Arc::clone(&cancel), Arc::clone(&stats));
        let handle = std::thread::spawn(move || {
            for item in items {
                if c.load(Ordering::Relaxed) {
                    break;
                }
                let item = item.map_err(|error| PipelineError::Stage {
                    stage: "source",
                    error,
                });
                let stop = item.is_err();
                let t = Instant::now();
                if tx.send(item).is_err() {
                    break; // downstream gone
                }
                StageStats::add(&s.blocked_ns, t);
                s.items.fetch_add(1, Ordering::Relaxed);
                if stop {
                    break;
                }
            }
        });
        Self {
            rx,
            threads: vec![("source", handle)],
            stats: vec![stats],
            cancel,
            capacity,
        }
    }

    /// Applies `f` to every item on `workers` threads, preserving order.
    #[must_use]
    pub fn map<U, F>(self, stage: &'static str, workers: usize, f: F) -> Pipeline<U, E>
    where
        U: Send + 'static,
        F: Fn(T) -> Result<U, E> + Send + Sync + 'static,
    {
        self.filter_map(stage, workers, move |t| f(t).map(Some))
    }

    /// Like [`Pipeline::map`], dropping items for which `f` returns `Ok(None)`.
    #[must_use]
    pub fn filter_map<U, F>(mut self, stage: &'static str, workers: usize, f: F) -> Pipeline<U, E>
    where
        U: Send + 'static,
        F: Fn(T) -> Result<Option<U>, E> + Send + Sync + 'static,
    {
        let workers = workers.max(1);
        let window = self.capacity.max(workers * 2);
        let stats = StageStats::new(stage, workers);
        let (work_tx, work_rx) = sync_channel::<(u64, T)>(workers);
        let work_rx = Arc::new(Mutex::new(work_rx));
        let (res_tx, res_rx) = sync_channel::<(u64, Item<Option<U>, E>)>(window);
        let (token_tx, token_rx) = sync_channel::<()>(window);
        for _ in 0..window {
            token_tx
                .send(())
                .expect("channel has room for `window` tokens");
        }
        let (out_tx, out_rx) = sync_channel(self.capacity);
        let f = Arc::new(f);

        // Dispatcher: numbers items and respects the window.
        let upstream = self.rx;
        let res_err = res_tx.clone();
        let dispatcher = std::thread::spawn(move || {
            for (seq, item) in (0u64..).zip(upstream) {
                if token_rx.recv().is_err() {
                    break; // reorder thread gone: downstream stopped
                }
                match item {
                    Ok(v) => {
                        if work_tx.send((seq, v)).is_err() {
                            break;
                        }
                    }
                    Err(e) => {
                        // Forward upstream errors in order, then stop reading.
                        let _ = res_err.send((seq, Err(e))); // if this fails, downstream is already gone
                        break;
                    }
                }
            }
        });
        self.threads.push((stage, dispatcher));

        for _ in 0..workers {
            let (rx, tx, f, s, cancel) = (
                Arc::clone(&work_rx),
                res_tx.clone(),
                Arc::clone(&f),
                Arc::clone(&stats),
                Arc::clone(&self.cancel),
            );
            let worker = std::thread::spawn(move || {
                loop {
                    // Lock only to receive; the guard is dropped before running `f`.
                    let job = rx.lock().unwrap_or_else(PoisonError::into_inner).recv();
                    let Ok((seq, v)) = job else { break };
                    if cancel.load(Ordering::Relaxed) {
                        break;
                    }
                    let t = Instant::now();
                    let out = match catch_unwind(AssertUnwindSafe(|| f(v))) {
                        Ok(Ok(u)) => Ok(u),
                        Ok(Err(error)) => Err(PipelineError::Stage { stage, error }),
                        Err(_) => Err(PipelineError::Panicked { stage }),
                    };
                    StageStats::add(&s.busy_ns, t);
                    if tx.send((seq, out)).is_err() {
                        break;
                    }
                }
            });
            self.threads.push((stage, worker));
        }
        drop(res_tx);

        // Reorder: emits in sequence order and returns window tokens.
        let (s, cancel) = (Arc::clone(&stats), Arc::clone(&self.cancel));
        let reorder = std::thread::spawn(move || {
            let mut next = 0u64;
            let mut pending: BTreeMap<u64, Item<Option<U>, E>> = BTreeMap::new();
            for (seq, item) in res_rx {
                pending.insert(seq, item);
                while let Some(item) = pending.remove(&next) {
                    next += 1;
                    let failed = item.is_err();
                    if failed {
                        cancel.store(true, Ordering::Relaxed);
                    }
                    let t = Instant::now();
                    let sent = match item {
                        Ok(None) => true, // filtered out
                        Ok(Some(u)) => out_tx.send(Ok(u)).is_ok(),
                        Err(e) => out_tx.send(Err(e)).is_ok(),
                    };
                    StageStats::add(&s.blocked_ns, t);
                    if !sent {
                        cancel.store(true, Ordering::Relaxed);
                        return;
                    }
                    s.items.fetch_add(1, Ordering::Relaxed);
                    if failed {
                        return;
                    }
                    let _ = token_tx.send(()); // fails only if the dispatcher has finished: fine
                }
            }
        });
        self.threads.push((stage, reorder));
        self.stats.push(stats);
        Pipeline {
            rx: out_rx,
            threads: self.threads,
            stats: self.stats,
            cancel: self.cancel,
            capacity: self.capacity,
        }
    }

    /// Consumes the output on the calling thread.
    ///
    /// # Errors
    /// The first stage error or panic, in input order.
    pub fn fold<A>(
        self,
        init: A,
        mut f: impl FnMut(A, T) -> A,
    ) -> Result<(A, Report), PipelineError<E>> {
        let mut acc = init;
        let mut failure = None;
        for item in &self.rx {
            match item {
                Ok(v) => acc = f(acc, v),
                Err(e) => {
                    failure = Some(e);
                    break;
                }
            }
        }
        self.cancel.store(true, Ordering::Relaxed);
        drop(self.rx); // unblocks any upstream sender so every thread can exit
        for (stage, handle) in self.threads {
            if handle.join().is_err() && failure.is_none() {
                // A panic outside a stage function (e.g. in the source iterator) ended the
                // stream early; without this check the output would look complete.
                failure = Some(PipelineError::Panicked { stage });
            }
        }
        if let Some(e) = failure {
            return Err(e);
        }
        let report = self
            .stats
            .iter()
            .map(|s| StageReport {
                name: s.name,
                workers: s.workers,
                items: s.items.load(Ordering::Relaxed),
                busy: Duration::from_nanos(s.busy_ns.load(Ordering::Relaxed)),
                blocked: Duration::from_nanos(s.blocked_ns.load(Ordering::Relaxed)),
            })
            .collect();
        Ok((acc, Report(report)))
    }

    /// Collects the output into a `Vec`.
    ///
    /// # Errors
    /// As [`Pipeline::fold`].
    pub fn collect(self) -> Result<(Vec<T>, Report), PipelineError<E>> {
        self.fold(Vec::new(), |mut v, t| {
            v.push(t);
            v
        })
    }
}
