//! Measures throughput with 1 shard vs many shards under multi-threaded load.
//! `cargo run --release -p ttl-cache --example contention`

use std::sync::Arc;
use std::time::{Duration, Instant};
use ttl_cache::Cache;

fn run(shards: usize, threads: usize) -> f64 {
    let cache = Arc::new(Cache::<u64, u64>::new(
        100_000,
        shards,
        Duration::from_secs(60),
    ));
    for k in 0..100_000 {
        cache.insert(k, k);
    }
    let ops_per_thread = 1_000_000u64;
    let start = Instant::now();
    let handles: Vec<_> = (0..threads as u64)
        .map(|t| {
            let c = Arc::clone(&cache);
            std::thread::spawn(move || {
                let mut x = t.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
                for _ in 0..ops_per_thread {
                    x ^= x << 13;
                    x ^= x >> 7;
                    x ^= x << 17;
                    let k = x % 100_000;
                    if x % 10 == 0 {
                        c.insert(k, x);
                    } else {
                        std::hint::black_box(c.get(&k));
                    }
                }
            })
        })
        .collect();
    for h in handles {
        h.join().expect("worker panicked");
    }
    #[expect(clippy::cast_precision_loss, reason = "throughput display")]
    let ops = (threads as u64 * ops_per_thread) as f64;
    ops / start.elapsed().as_secs_f64()
}

fn main() {
    let threads = std::thread::available_parallelism().map_or(4, std::num::NonZero::get);
    println!("{threads} threads, 90% get / 10% insert, 100k keys");
    for shards in [1, 4, 16, 64] {
        println!("{shards:>3} shard(s): {:>12.0} ops/s", run(shards, threads));
    }
}
