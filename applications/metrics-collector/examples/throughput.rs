//! Ingest throughput (in-process, by threads × shards) and UDP loss under a burst.
//! `cargo run --release -p metrics-collector --example throughput`

use metrics_collector::Collector;
use metrics_collector::server::udp_loop;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};
use tokio_util::sync::CancellationToken;

/// 20-line datagrams over 1 000 series (100 names × 10 tag values), mixed kinds.
fn datagrams(n: usize) -> Vec<String> {
    (0..n)
        .map(|d| {
            (0..20)
                .map(|i| {
                    let k = d * 20 + i;
                    match k % 3 {
                        0 => format!("app.requests_{}:1|c|#route:r{}", k % 100, k % 10),
                        1 => format!(
                            "app.latency_{}:{}.5|ms|#route:r{}",
                            k % 100,
                            k % 500,
                            k % 10
                        ),
                        _ => format!("app.queue_{}:{}|g|#route:r{}", k % 100, k % 50, k % 10),
                    }
                })
                .collect::<Vec<_>>()
                .join("\n")
        })
        .collect()
}

fn in_process(threads: usize, shards: usize, data: &Arc<Vec<String>>) -> f64 {
    let c = Arc::new(Collector::new(shards, 100_000));
    let start = Instant::now();
    std::thread::scope(|s| {
        for t in 0..threads {
            let (c, data) = (Arc::clone(&c), Arc::clone(data));
            s.spawn(move || {
                for d in data.iter().skip(t).step_by(threads) {
                    c.ingest(d);
                }
            });
        }
    });
    let lines = c.stats.lines.load(Ordering::Relaxed);
    assert_eq!(lines, data.len() as u64 * 20);
    #[expect(clippy::cast_precision_loss, reason = "display only")]
    let rate = lines as f64 / start.elapsed().as_secs_f64();
    rate
}

#[tokio::main]
async fn main() {
    let cores = std::thread::available_parallelism().map_or(4, std::num::NonZero::get);
    let data = Arc::new(datagrams(100_000)); // 2 M lines
    println!("in-process ingest, 2 000 000 lines, 1 000 series");
    for (threads, shards) in [(1, 1), (cores, 1), (cores, 16)] {
        println!(
            "  {threads:>2} thread(s), {shards:>2} shard(s): {:>12.0} lines/s",
            in_process(threads, shards, &data)
        );
    }

    // UDP burst: one sender as fast as possible into one receive loop.
    let c = Arc::new(Collector::new(16, 100_000));
    let cancel = CancellationToken::new();
    let sock = tokio::net::UdpSocket::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let addr = sock.local_addr().expect("addr");
    let rx = tokio::spawn(udp_loop(sock, Arc::clone(&c), cancel.clone()));
    let tx = tokio::net::UdpSocket::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let burst = 100_000usize;
    let start = Instant::now();
    for d in data.iter().take(burst) {
        tx.send_to(d.as_bytes(), addr).await.expect("send");
    }
    let sent_in = start.elapsed();
    tokio::time::sleep(Duration::from_millis(500)).await; // let the receiver drain
    cancel.cancel();
    rx.await.expect("receiver");
    let got = c.stats.packets.load(Ordering::Relaxed);
    #[expect(clippy::cast_precision_loss, reason = "display only")]
    let loss = 100.0 * (burst as f64 - got as f64) / burst as f64;
    println!(
        "UDP burst: sent {burst} datagrams (20 lines each) in {sent_in:.2?}; received {got} ({loss:.1}% lost)"
    );
}
