//! Behaviour tests. Tokio's paused clock makes backoff and timeouts instant and deterministic.
use job_processor::{Config, Failure, Job, Processor, RetryPolicy, Status, SubmitError};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

fn cfg() -> Config {
    Config {
        queue_capacity: 16,
        concurrency: 2,
        attempt_timeout: Duration::from_secs(1),
        retry: RetryPolicy {
            max_attempts: 3,
            base: Duration::from_millis(100),
            max: Duration::from_secs(1),
        },
    }
}

async fn wait_for(p: &Processor, id: u64, done: impl Fn(&Status) -> bool) -> Status {
    for _ in 0..10_000 {
        if let Some(s) = p.status(id).filter(|s| done(s)) {
            return s;
        }
        tokio::time::sleep(Duration::from_millis(10)).await; // virtual time
    }
    panic!(
        "job {id} never reached the expected state: {:?}",
        p.status(id)
    );
}

fn terminal(s: &Status) -> bool {
    matches!(
        s,
        Status::Succeeded { .. } | Status::Dead { .. } | Status::Cancelled
    )
}

#[tokio::test(start_paused = true)]
async fn retries_then_succeeds_or_dead_letters() {
    let calls = Arc::new(AtomicU32::new(0));
    let c = Arc::clone(&calls);
    let (p, runner) = Processor::start(cfg(), move |job: Job| {
        let c = Arc::clone(&c);
        async move {
            c.fetch_add(1, Ordering::Relaxed);
            match job.kind.as_str() {
                "flaky" if job.attempt < 3 => Err(Failure::Retryable("503".into())),
                "flaky" | "ok" => Ok(()),
                "bad" => Err(Failure::Permanent("invalid payload".into())),
                _ => Err(Failure::Retryable("down".into())),
            }
        }
    });
    let flaky = p.submit("flaky", "", None).unwrap();
    let bad = p.submit("bad", "", None).unwrap();
    let down = p.submit("down", "", None).unwrap();
    assert_eq!(
        wait_for(&p, flaky, terminal).await,
        Status::Succeeded { attempts: 3 }
    );
    assert_eq!(
        wait_for(&p, bad, terminal).await,
        Status::Dead {
            attempts: 1,
            error: "invalid payload".into()
        }
    );
    assert_eq!(
        wait_for(&p, down, terminal).await,
        Status::Dead {
            attempts: 3,
            error: "down".into()
        }
    );
    assert_eq!(calls.load(Ordering::Relaxed), 3 + 1 + 3);
    let dead: Vec<u64> = p.dead_letters().iter().map(|(j, _)| j.id).collect();
    assert_eq!(dead.len(), 2);
    assert!(p.requeue_dead(bad).unwrap().is_some());
    assert!(p.shutdown(runner, Duration::from_secs(5)).await);
}

/// Decrements on drop, so the count stays right even when the handler future is dropped by a
/// timeout or cancellation (code after an `.await` would never run in that case).
struct ActiveGuard(Arc<AtomicU32>);
impl Drop for ActiveGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

#[tokio::test(start_paused = true)]
async fn timeouts_are_retryable_and_concurrency_is_bounded() {
    let active = Arc::new(AtomicU32::new(0));
    let peak = Arc::new(AtomicU32::new(0));
    let (a, pk) = (Arc::clone(&active), Arc::clone(&peak));
    let (p, runner) = Processor::start(cfg(), move |job: Job| {
        let (a, pk) = (Arc::clone(&a), Arc::clone(&pk));
        async move {
            let now = a.fetch_add(1, Ordering::SeqCst) + 1;
            let _guard = ActiveGuard(a);
            pk.fetch_max(now, Ordering::SeqCst);
            let work = if job.kind == "slow" {
                Duration::from_secs(10)
            } else {
                Duration::from_millis(50)
            };
            tokio::time::sleep(work).await;
            Ok(())
        }
    });
    let slow = p.submit("slow", "", None).unwrap();
    let ids: Vec<u64> = (0..8)
        .map(|_| p.submit("fast", "", None).unwrap())
        .collect();
    for id in ids {
        assert!(matches!(
            wait_for(&p, id, terminal).await,
            Status::Succeeded { .. }
        ));
    }
    match wait_for(&p, slow, terminal).await {
        Status::Dead { attempts: 3, error } => assert!(error.contains("timed out"), "{error}"),
        other => panic!("{other:?}"),
    }
    assert_eq!(
        peak.load(Ordering::SeqCst),
        2,
        "concurrency limit reached but not exceeded"
    );
    assert_eq!(
        active.load(Ordering::SeqCst),
        0,
        "timed-out handlers were dropped"
    );
    assert!(p.shutdown(runner, Duration::from_secs(5)).await);
}

#[tokio::test(start_paused = true)]
async fn backpressure_idempotency_and_cancellation() {
    let small = Config {
        queue_capacity: 2,
        concurrency: 1,
        ..cfg()
    };
    let (p, _runner) = Processor::start(small, |_job: Job| async {
        tokio::time::sleep(Duration::from_secs(60)).await;
        Ok(())
    });
    let first = p.submit("long", "", Some("key-1")).unwrap();
    assert_eq!(
        p.submit("long", "", Some("key-1")).unwrap(),
        first,
        "deduplicated"
    );
    wait_for(&p, first, |s| matches!(s, Status::Running { .. })).await;
    let q1 = p.submit("long", "", None).unwrap();
    let _q2 = p.submit("long", "", None).unwrap();
    assert_eq!(p.submit("long", "", None), Err(SubmitError::QueueFull));
    assert_eq!(p.metrics.rejected.load(Ordering::Relaxed), 1);

    assert!(p.cancel(first));
    assert_eq!(wait_for(&p, first, terminal).await, Status::Cancelled);
    assert!(!p.cancel(first), "already finished");
    assert!(p.cancel(q1));
    assert_eq!(
        wait_for(&p, q1, terminal).await,
        Status::Cancelled,
        "queued job skipped"
    );
    assert!(!p.cancel(999));
}

#[tokio::test(start_paused = true)]
async fn shutdown_cancels_after_grace() {
    let (p, runner) = Processor::start(cfg(), |_job: Job| async {
        tokio::time::sleep(Duration::from_secs(3600)).await;
        Ok(())
    });
    let id = p.submit("forever", "", None).unwrap();
    wait_for(&p, id, |s| matches!(s, Status::Running { .. })).await;
    let observer = p.clone();
    assert!(
        !p.shutdown(runner, Duration::from_secs(2)).await,
        "did not drain in time"
    );
    assert_eq!(observer.status(id), Some(Status::Cancelled));
    assert_eq!(observer.submit("late", "", None), Err(SubmitError::Closed));
}
