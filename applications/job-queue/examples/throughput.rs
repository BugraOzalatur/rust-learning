//! End-to-end throughput: pre-insert N no-op jobs, start W workers × C slots, time the drain.
//! Measures queue overhead (claim + result write), not handler work.
//! `cargo run --release --example throughput` (needs Docker).

use job_queue::store::Store;
use job_queue::worker::{Registry, Worker, WorkerConfig};
use serde_json::Value;
use std::time::{Duration, Instant};
use testcontainers_modules::postgres::Postgres;
use testcontainers_modules::testcontainers::ImageExt;
use testcontainers_modules::testcontainers::runners::AsyncRunner;
use tokio_util::sync::CancellationToken;

const JOBS: usize = 5_000;

async fn drain(store: &Store, workers: usize, slots: usize) {
    sqlx::query("TRUNCATE jobs")
        .execute(store.pool())
        .await
        .expect("truncate");
    // Bulk insert: submission speed is not what's measured here.
    sqlx::query(
        "INSERT INTO jobs (id, queue, kind, payload, max_attempts)
         SELECT gen_random_uuid(), 'default', 'noop', 'null'::jsonb, 5 FROM generate_series(1, $1)",
    )
    .bind(i64::try_from(JOBS).expect("fits"))
    .execute(store.pool())
    .await
    .expect("seed");
    let stop = CancellationToken::new();
    let start = Instant::now();
    let handles: Vec<_> = (0..workers)
        .map(|_| {
            let mut reg = Registry::default();
            reg.register("noop", |_| async { Ok(Value::Null) });
            let mut cfg = WorkerConfig::new(&["default"]);
            cfg.concurrency = slots;
            cfg.poll_interval = Duration::from_millis(50);
            cfg.retention = None;
            tokio::spawn(Worker::new(store.clone(), reg, cfg).run(stop.clone()))
        })
        .collect();
    loop {
        let (left,): (i64,) =
            sqlx::query_as("SELECT count(*) FROM jobs WHERE status <> 'succeeded'")
                .fetch_one(store.pool())
                .await
                .expect("count");
        if left == 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let took = start.elapsed();
    stop.cancel();
    for h in handles {
        h.await.expect("join");
    }
    #[expect(clippy::cast_precision_loss, reason = "display only")]
    let rate = JOBS as f64 / took.as_secs_f64();
    println!(
        "{workers} worker(s) × {slots:>2} slots   {rate:>7.0} jobs/s   ({JOBS} jobs in {took:.2?})"
    );
}

#[tokio::main]
async fn main() {
    let pg = Postgres::default()
        .with_tag("17-alpine")
        .start()
        .await
        .expect("docker postgres");
    let url = format!(
        "postgres://postgres:postgres@{}:{}/postgres",
        pg.get_host().await.expect("host"),
        pg.get_host_port_ipv4(5432).await.expect("port")
    );
    let store = Store::connect(&url, 40, Duration::from_secs(5))
        .await
        .expect("connect");
    job_queue::MIGRATOR
        .run(store.pool())
        .await
        .expect("migrate");
    println!("PostgreSQL 17 (Docker), no-op handler, pool 40 shared by all workers");
    drain(&store, 1, 1).await; // warm-up, discarded below
    for (w, c) in [(1, 1), (1, 8), (1, 32), (4, 8), (8, 8)] {
        drain(&store, w, c).await;
    }
}
