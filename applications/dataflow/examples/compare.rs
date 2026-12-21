//! Sequential vs Rayon vs `dataflow` on the same work, at two per-item costs.
//! `cargo run --release -p dataflow --example compare`

use dataflow::Pipeline;
use rayon::prelude::*;
use std::hint::black_box;
use std::time::{Duration, Instant};

/// CPU-bound work: `rounds` iterations of a 64-bit mixing function.
fn work(x: u64, rounds: u32) -> u64 {
    let mut h = x;
    for _ in 0..rounds {
        h ^= h >> 33;
        h = h.wrapping_mul(0xff51_afd7_ed55_8ccd);
        h ^= h >> 33;
    }
    h
}

fn best_of(n: usize, mut f: impl FnMut() -> u64) -> (Duration, u64) {
    let mut best = Duration::MAX;
    let mut out = 0;
    for _ in 0..n {
        let t = Instant::now();
        out = black_box(f());
        best = best.min(t.elapsed());
    }
    (best, out)
}

fn main() {
    let threads = std::thread::available_parallelism().map_or(4, std::num::NonZero::get);
    println!("{threads} hardware threads; best of 3 runs each");
    for (items, rounds) in [(20_000u64, 20_000u32), (2_000_000, 10)] {
        println!("\n{items} items × {rounds} rounds/item");
        let (seq, a) = best_of(3, || {
            (0..items)
                .map(|x| work(x, rounds))
                .fold(0, u64::wrapping_add)
        });
        let (par, b) = best_of(3, || {
            (0..items)
                .into_par_iter()
                .map(|x| work(x, rounds))
                .reduce(|| 0, u64::wrapping_add)
        });
        let (pipe, c) = best_of(3, || {
            Pipeline::<u64, std::convert::Infallible>::source((0..items).map(Ok), 256)
                .map("work", threads, move |x| Ok(work(x, rounds)))
                .fold(0, u64::wrapping_add)
                .map(|(sum, _)| sum)
                .expect("work() never fails; only a panic could stop the pipeline")
        });
        // Same pipeline, but each item is a batch of 4096 inputs: channel and lock costs are
        // paid once per batch instead of once per input.
        let (batched, d) = best_of(3, || {
            let batches =
                (0..items.div_ceil(4096)).map(move |i| Ok((i * 4096)..((i + 1) * 4096).min(items)));
            Pipeline::<std::ops::Range<u64>, std::convert::Infallible>::source(batches, 64)
                .map("work", threads, move |r| {
                    Ok(r.map(|x| work(x, rounds)).fold(0, u64::wrapping_add))
                })
                .fold(0, u64::wrapping_add)
                .map(|(sum, _)| sum)
                .expect("work() never fails; only a panic could stop the pipeline")
        });
        assert!(a == b && b == c && c == d, "all four must agree");
        println!("  sequential {seq:>12.2?}");
        println!(
            "  rayon      {par:>12.2?}  ({:.1}× sequential)",
            seq.as_secs_f64() / par.as_secs_f64()
        );
        println!(
            "  dataflow   {pipe:>12.2?}  ({:.3}× sequential)",
            seq.as_secs_f64() / pipe.as_secs_f64()
        );
        println!(
            "  batched    {batched:>12.2?}  ({:.1}× sequential)",
            seq.as_secs_f64() / batched.as_secs_f64()
        );
    }
}
