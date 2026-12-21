//! Memory-related comparisons: AoS vs SoA, clone vs borrow, fresh vs reused buffers.
use benchmarks::{layout, strings};
use criterion::{BenchmarkId, Criterion, Throughput, criterion_group, criterion_main};
use std::hint::black_box;
use std::time::Duration;

fn aos_soa(c: &mut Criterion) {
    let mut g = c.benchmark_group("total_mass");
    for n in [10_000usize, 1_000_000] {
        let (aos, soa) = layout::make(n);
        g.throughput(Throughput::Elements(n as u64));
        g.bench_with_input(BenchmarkId::new("aos", n), &aos, |b, a| {
            b.iter(|| layout::total_mass_aos(black_box(a)));
        });
        g.bench_with_input(BenchmarkId::new("soa", n), &soa, |b, s| {
            b.iter(|| layout::total_mass_soa(black_box(s)));
        });
    }
    g.finish();

    let mut g = c.benchmark_group("id_checksum");
    for n in [10_000usize, 1_000_000] {
        let (aos, soa) = layout::make(n);
        g.throughput(Throughput::Elements(n as u64));
        g.bench_with_input(BenchmarkId::new("aos", n), &aos, |b, a| {
            b.iter(|| layout::id_checksum_aos(black_box(a)));
        });
        g.bench_with_input(BenchmarkId::new("soa", n), &soa, |b, s| {
            b.iter(|| layout::id_checksum_soa(black_box(s)));
        });
    }
    g.finish();
}

fn clone_vs_borrow(c: &mut Criterion) {
    let words = strings::sample_words(100_000);
    let mut g = c.benchmark_group("distinct_words_100k");
    g.bench_function("clone_into_set", |b| {
        b.iter(|| strings::distinct_long_words_owned(black_box(&words)));
    });
    g.bench_function("borrow_into_set", |b| {
        b.iter(|| strings::distinct_long_words_borrowed(black_box(&words)));
    });
    g.finish();
}

fn buffers(c: &mut Criterion) {
    let rows: Vec<(u32, f64)> = (0..1_000).map(|i| (i, f64::from(i) * 1.5)).collect();
    let mut g = c.benchmark_group("render_1k_rows");
    g.bench_function("fresh_string", |b| {
        b.iter(|| strings::render_fresh(black_box(&rows)));
    });
    let mut buf = String::new();
    g.bench_function("reused_buffer", |b| {
        b.iter(|| {
            strings::render_into(black_box(&rows), &mut buf);
            buf.len()
        });
    });
    g.finish();
}

criterion_group! {
    name = benches;
    config = Criterion::default().warm_up_time(Duration::from_secs(1)).measurement_time(Duration::from_secs(3)).sample_size(50);
    targets = aos_soa, clone_vs_borrow, buffers
}
criterion_main!(benches);
