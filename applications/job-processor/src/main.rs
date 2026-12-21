//! Demo: `cargo run -p job-processor -- [JOBS]` submits simulated jobs (some flaky, some
//! permanently failing), waits for them, and prints outcomes and metrics.

use job_processor::{Config, Failure, Job, Processor, Status};
use std::sync::atomic::Ordering;
use std::time::Duration;

#[tokio::main]
async fn main() {
    let n: u64 = std::env::args()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(20);
    let cfg = Config {
        concurrency: 4,
        attempt_timeout: Duration::from_millis(500),
        ..Config::default()
    };
    let (p, runner) = Processor::start(cfg, |job: Job| async move {
        tokio::time::sleep(Duration::from_millis(20)).await; // simulated I/O
        let id: u64 = job.payload.parse().unwrap_or(0);
        match id % 5 {
            0 if job.attempt < 3 => Err(Failure::Retryable("upstream 503".into())),
            4 => Err(Failure::Permanent("invalid recipient".into())),
            _ => Ok(()),
        }
    });
    let ids: Vec<_> = (0..n)
        .filter_map(|i| {
            p.submit("send-email", &i.to_string(), Some(&format!("email-{i}")))
                .ok()
        })
        .collect();
    loop {
        let done = ids
            .iter()
            .filter(|id| {
                matches!(
                    p.status(**id),
                    Some(Status::Succeeded { .. } | Status::Dead { .. } | Status::Cancelled)
                )
            })
            .count();
        if done == ids.len() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    for id in &ids {
        println!(
            "job {id:>3}: {:?}",
            p.status(*id).unwrap_or(Status::Cancelled)
        );
    }
    let m = &p.metrics;
    println!(
        "\nsubmitted={} attempts={} succeeded={} dead={}",
        m.submitted.load(Ordering::Relaxed),
        m.attempts.load(Ordering::Relaxed),
        m.succeeded.load(Ordering::Relaxed),
        m.dead.load(Ordering::Relaxed)
    );
    let drained = p.shutdown(runner, Duration::from_secs(5)).await;
    println!("shutdown drained: {drained}");
}
