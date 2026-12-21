//! Sequential vs Rayon on a cheap per-element operation, at two input sizes.
use concurrency_examples::parallel::{sum_of_squares_par, sum_of_squares_seq};
use criterion::{BenchmarkId, Criterion, Throughput, criterion_group, criterion_main};
use std::hint::black_box;
use std::time::Duration;

fn bench(c: &mut Criterion) {
    let mut g = c.benchmark_group("sum_of_squares");
    for n in [1_000usize, 100_000, 10_000_000] {
        let data: Vec<u64> = (0..n as u64).collect();
        g.throughput(Throughput::Elements(n as u64));
        g.bench_with_input(BenchmarkId::new("sequential", n), &data, |b, d| {
            b.iter(|| sum_of_squares_seq(black_box(d)));
        });
        g.bench_with_input(BenchmarkId::new("rayon", n), &data, |b, d| {
            b.iter(|| sum_of_squares_par(black_box(d)));
        });
    }
    g.finish();
}

criterion_group! {
    name = benches;
    config = Criterion::default().warm_up_time(Duration::from_secs(1)).measurement_time(Duration::from_secs(3)).sample_size(50);
    targets = bench
}
criterion_main!(benches);
