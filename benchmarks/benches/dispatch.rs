//! Static vs dynamic vs enum dispatch over the same discount rules.
use criterion::{BenchmarkId, Criterion, criterion_group, criterion_main};
use intermediate_examples::dispatch::{Discount, Fixed, Percent, Rule};
use std::hint::black_box;
use std::time::Duration;

fn bench(c: &mut Criterion) {
    let n = 10_000;
    let prices: Vec<u64> = (0..n).map(|i| 1_000 + (i * 37) % 10_000).collect();
    // Alternate two rule types so dynamic and enum dispatch can't be trivially devirtualized.
    let dyn_rules: Vec<Box<dyn Discount>> = (0..n)
        .map(|i| -> Box<dyn Discount> {
            if i % 2 == 0 {
                Box::new(Percent(10))
            } else {
                Box::new(Fixed(250))
            }
        })
        .collect();
    let enum_rules: Vec<Rule> = (0..n)
        .map(|i| {
            if i % 2 == 0 {
                Rule::Percent(Percent(10))
            } else {
                Rule::Fixed(Fixed(250))
            }
        })
        .collect();

    let mut g = c.benchmark_group("dispatch_10k_calls");
    g.bench_function(BenchmarkId::new("static_generic", "Percent"), |b| {
        b.iter(|| intermediate_examples::dispatch::total_static(&Percent(10), black_box(&prices)));
    });
    g.bench_function(BenchmarkId::new("dyn_trait", "mixed"), |b| {
        b.iter(|| {
            dyn_rules
                .iter()
                .zip(black_box(&prices))
                .map(|(r, &p)| r.apply(p))
                .sum::<u64>()
        });
    });
    g.bench_function(BenchmarkId::new("enum_match", "mixed"), |b| {
        b.iter(|| {
            enum_rules
                .iter()
                .zip(black_box(&prices))
                .map(|(r, &p)| r.apply(p))
                .sum::<u64>()
        });
    });
    g.finish();
}

criterion_group! {
    name = benches;
    config = Criterion::default().warm_up_time(Duration::from_secs(1)).measurement_time(Duration::from_secs(3)).sample_size(50);
    targets = bench
}
criterion_main!(benches);
