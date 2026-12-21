//! Runs a few jobs for 5 seconds of real time and prints their stats.
//! `cargo run -p scheduler --example demo`

use scheduler::{JobError, JobSpec, Schedule, Scheduler};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0));
    let s = Scheduler::start(now, 4);
    let tick = s
        .add(
            JobSpec::new("tick", Schedule::Every(Duration::from_millis(500))),
            || async {
                println!("tick");
                Ok::<(), JobError>(())
            },
        )
        .expect("valid schedule");
    let slow = s
        .add(
            JobSpec::new("slow", Schedule::Every(Duration::from_secs(1))),
            || async {
                tokio::time::sleep(Duration::from_millis(2500)).await; // longer than its interval
                Ok::<(), JobError>(())
            },
        )
        .expect("valid schedule");
    let flaky = s
        .add(
            JobSpec::new("flaky", Schedule::Once(Duration::from_secs(2))),
            || async { Err::<(), JobError>("upstream unavailable".into()) },
        )
        .expect("valid schedule");
    tokio::time::sleep(Duration::from_secs(5)).await;
    for (name, id) in [("tick", tick), ("slow", slow), ("flaky", flaky)] {
        println!("{name:<6} {:?}", s.stats(id).expect("known job"));
    }
    println!("drained: {}", s.shutdown(Duration::from_secs(3)).await);
}
