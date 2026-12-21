//! Two threads, each incrementing its own atomic counter 1M times:
//! counters on the same cache line vs on separate lines.
use benchmarks::false_sharing::{
    Adjacent, Separate, Separate64, run_adjacent, run_separate, run_separate64,
};
use criterion::{Criterion, criterion_group, criterion_main};
use std::hint::black_box;
use std::time::Duration;

const ITERS: u64 = 1_000_000;

fn bench(c: &mut Criterion) {
    let mut g = c.benchmark_group("false_sharing_2x1M_increments");
    g.bench_function("same_cache_line", |b| {
        b.iter(|| run_adjacent(black_box(&Adjacent::default()), ITERS));
    });
    g.bench_function("padded_64B", |b| {
        b.iter(|| run_separate64(black_box(&Separate64::default()), ITERS));
    });
    g.bench_function("padded_128B", |b| {
        b.iter(|| run_separate(black_box(&Separate::default()), ITERS));
    });
    g.finish();
}

criterion_group! {
    name = benches;
    config = Criterion::default().warm_up_time(Duration::from_secs(1)).measurement_time(Duration::from_secs(5)).sample_size(30);
    targets = bench
}
criterion_main!(benches);
