//! Scheduler behaviour on Tokio's paused clock: no real waiting, exact timing.
use scheduler::{Cron, JobError, JobSpec, Overlap, Schedule, ScheduleError, Scheduler};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use tokio::time::{Instant, sleep};

const SUN_2026_12_13_235930: i64 = 1_797_206_370; // computed with Python's datetime (UTC)

fn counter() -> (
    Arc<AtomicU64>,
    impl Fn() -> std::future::Ready<Result<(), JobError>> + Send + Sync + 'static,
) {
    let n = Arc::new(AtomicU64::new(0));
    let c = Arc::clone(&n);
    (n, move || {
        c.fetch_add(1, Ordering::SeqCst);
        std::future::ready(Ok(()))
    })
}

// ANCHOR: paused_clock
#[tokio::test(start_paused = true)]
async fn interval_and_one_shot() {
    let s = Scheduler::start(0, 8);
    let (every, f) = counter();
    let id = s
        .add(
            JobSpec::new("tick", Schedule::Every(Duration::from_secs(10))),
            f,
        )
        .unwrap();
    let (once, g) = counter();
    let once_id = s
        .add(
            JobSpec::new("once", Schedule::Once(Duration::from_secs(15))),
            g,
        )
        .unwrap();
    sleep(Duration::from_secs(35)).await;
    assert_eq!(every.load(Ordering::SeqCst), 3, "runs at 10, 20, 30");
    assert_eq!(once.load(Ordering::SeqCst), 1);
    assert!(!s.is_scheduled(once_id), "one-shot removed after running");
    assert_eq!(
        s.stats(once_id).unwrap().succeeded,
        1,
        "its stats are still available"
    );
    assert!(s.remove(id));
    sleep(Duration::from_secs(60)).await;
    assert_eq!(
        every.load(Ordering::SeqCst),
        3,
        "removed job doesn't run again"
    );
    assert_eq!(s.stats(id).unwrap().started, 3);
    assert!(s.shutdown(Duration::from_secs(1)).await);
}
// ANCHOR_END: paused_clock

#[tokio::test(start_paused = true)]
async fn cron_uses_wall_time() {
    let s = Scheduler::start(SUN_2026_12_13_235930, 8);
    let (n, f) = counter();
    let started = Instant::now();
    let fired = Arc::new(std::sync::Mutex::new(Vec::new()));
    let fired2 = Arc::clone(&fired);
    let id = s
        .add(
            JobSpec::new(
                "midnight",
                Schedule::Cron(Cron::parse("0 0 * * *").unwrap()),
            ),
            move || {
                fired2.lock().unwrap().push(started.elapsed());
                f()
            },
        )
        .unwrap();
    sleep(Duration::from_secs(2 * 86_400)).await;
    assert_eq!(n.load(Ordering::SeqCst), 2);
    assert_eq!(
        *fired.lock().unwrap(),
        [Duration::from_secs(30), Duration::from_secs(30 + 86_400)]
    );
    assert_eq!(s.stats(id).unwrap().succeeded, 2);
    assert_eq!(
        s.add(
            JobSpec::new("never", Schedule::Cron(Cron::parse("0 0 30 2 *").unwrap())),
            counter().1
        )
        .unwrap_err(),
        ScheduleError::NeverFires
    );
    assert_eq!(
        s.add(
            JobSpec::new("zero", Schedule::Every(Duration::ZERO)),
            counter().1
        )
        .unwrap_err(),
        ScheduleError::Zero
    );
}

fn slow(
    d: Duration,
    runs: Arc<AtomicU64>,
) -> impl Fn() -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), JobError>> + Send>>
+ Send
+ Sync {
    move || {
        let runs = Arc::clone(&runs);
        Box::pin(async move {
            runs.fetch_add(1, Ordering::SeqCst);
            sleep(d).await;
            Ok(())
        })
    }
}

#[tokio::test(start_paused = true)]
async fn overlap_policies() {
    let s = Scheduler::start(0, 16);
    let (skip_runs, par_runs) = (Arc::new(AtomicU64::new(0)), Arc::new(AtomicU64::new(0)));
    let skip = s
        .add(
            JobSpec::new("skip", Schedule::Every(Duration::from_secs(10))),
            slow(Duration::from_secs(25), Arc::clone(&skip_runs)),
        )
        .unwrap();
    let mut spec = JobSpec::new("parallel", Schedule::Every(Duration::from_secs(10)));
    spec.overlap = Overlap::Parallel(2);
    let par = s
        .add(spec, slow(Duration::from_secs(25), Arc::clone(&par_runs)))
        .unwrap();
    sleep(Duration::from_secs(45)).await; // due at 10, 20, 30, 40
    // Skip: 10 runs (until 35); 20 and 30 skipped; 40 runs.
    let st = s.stats(skip).unwrap();
    assert_eq!((st.started, st.skipped), (2, 2));
    // Parallel(2): 10 and 20 run; 30 skipped (two active); 40 runs (10's run ended at 35).
    let st = s.stats(par).unwrap();
    assert_eq!((st.started, st.skipped), (3, 1));
    assert_eq!(
        skip_runs.load(Ordering::SeqCst) + par_runs.load(Ordering::SeqCst),
        5
    );
}

#[tokio::test(start_paused = true)]
async fn failures_timeouts_and_panics_are_recorded() {
    let s = Scheduler::start(0, 4);
    let fails = s
        .add(
            JobSpec::new("err", Schedule::Once(Duration::from_secs(1))),
            || async { Err::<(), JobError>("disk full".into()) },
        )
        .unwrap();
    let mut spec = JobSpec::new("hang", Schedule::Once(Duration::from_secs(1)));
    spec.timeout = Duration::from_secs(5);
    let hangs = s
        .add(spec, || async {
            sleep(Duration::from_secs(3600)).await;
            Ok(())
        })
        .unwrap();
    let panics = s
        .add(
            JobSpec::new("panic", Schedule::Once(Duration::from_secs(1))),
            || async {
                let v: Vec<u8> = Vec::new();
                let _ = v[1]; // index out of bounds: panics inside the job
                Ok(())
            },
        )
        .unwrap();
    sleep(Duration::from_secs(10)).await;
    assert_eq!(
        s.stats(fails).unwrap().last_error.as_deref(),
        Some("disk full")
    );
    assert_eq!(
        s.stats(hangs).unwrap().last_error.as_deref(),
        Some("timed out after 5s")
    );
    let p = s.stats(panics).unwrap();
    assert_eq!(
        (p.failed, p.last_error.as_deref()),
        (1, Some("job panicked"))
    );
    assert!(s.shutdown(Duration::from_secs(1)).await);
}

#[tokio::test(start_paused = true)]
async fn global_concurrency_cap() {
    let s = Scheduler::start(0, 2);
    let active = Arc::new(AtomicU64::new(0));
    let peak = Arc::new(AtomicU64::new(0));
    for i in 0..6 {
        let (a, p) = (Arc::clone(&active), Arc::clone(&peak));
        s.add(
            JobSpec::new(format!("j{i}"), Schedule::Once(Duration::from_secs(1))),
            move || {
                let (a, p) = (Arc::clone(&a), Arc::clone(&p));
                async move {
                    let now = a.fetch_add(1, Ordering::SeqCst) + 1;
                    p.fetch_max(now, Ordering::SeqCst);
                    sleep(Duration::from_secs(10)).await;
                    a.fetch_sub(1, Ordering::SeqCst);
                    Ok(())
                }
            },
        )
        .unwrap();
    }
    sleep(Duration::from_secs(40)).await;
    assert_eq!(peak.load(Ordering::SeqCst), 2);
    assert_eq!(
        active.load(Ordering::SeqCst),
        0,
        "all six finished (3 waves of 2)"
    );
}

#[tokio::test(start_paused = true)]
async fn shutdown_waits_then_aborts() {
    let s = Scheduler::start(0, 4);
    let done = Arc::new(AtomicU64::new(0));
    let d = Arc::clone(&done);
    s.add(
        JobSpec::new("long", Schedule::Once(Duration::from_secs(1))),
        move || {
            let d = Arc::clone(&d);
            async move {
                sleep(Duration::from_secs(30)).await;
                d.fetch_add(1, Ordering::SeqCst);
                Ok(())
            }
        },
    )
    .unwrap();
    sleep(Duration::from_secs(2)).await;
    assert!(
        !s.shutdown(Duration::from_secs(5)).await,
        "job outlives the grace period"
    );
    sleep(Duration::from_secs(60)).await;
    assert_eq!(
        done.load(Ordering::SeqCst),
        0,
        "aborted job never completed"
    );
}
