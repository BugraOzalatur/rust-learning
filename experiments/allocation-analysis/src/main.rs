//! `cargo run -p allocation-analysis --release`
//!
//! Prints how many heap allocations common idioms perform. Counts are exact
//! (not sampled) for this binary, its toolchain and its target. Growth
//! strategies and small-size optimizations are **std implementation
//! details**, so treat the numbers as observations, not guarantees.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::hint::black_box;
use unsafe_rust::counting_alloc::{CountingAlloc, Stats};

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc::new();

fn row(name: &str, s: Stats) {
    println!(
        "{name:<52} {:>6} {:>8} {:>10}",
        s.allocs, s.reallocs, s.bytes
    );
}

fn main() {
    let words: Vec<String> = (0..1000).map(|i| format!("w{}", i % 100)).collect();
    println!(
        "{:<52} {:>6} {:>8} {:>10}",
        "scenario", "allocs", "reallocs", "bytes"
    );
    println!("{}", "-".repeat(80));

    row(
        "iterator map+filter+sum over 1000 ints",
        ALLOC
            .measure(|| {
                black_box(
                    (0..1000u64)
                        .filter(|x| x % 3 == 0)
                        .map(|x| x * x)
                        .sum::<u64>(),
                )
            })
            .1,
    );
    row(
        "Vec::new + 1000 push",
        ALLOC
            .measure(|| {
                let mut v = Vec::new();
                for i in 0..1000u32 {
                    v.push(i);
                }
                black_box(v)
            })
            .1,
    );
    row(
        "Vec::with_capacity(1000) + 1000 push",
        ALLOC
            .measure(|| {
                let mut v = Vec::with_capacity(1000);
                for i in 0..1000u32 {
                    v.push(i);
                }
                black_box(v)
            })
            .1,
    );
    row(
        "(0..1000).collect::<Vec<_>>() (exact size hint)",
        ALLOC
            .measure(|| black_box((0..1000u32).collect::<Vec<_>>()))
            .1,
    );
    row(
        "filter().collect() (unknown final size)",
        ALLOC
            .measure(|| black_box((0..1000u32).filter(|x| x % 2 == 0).collect::<Vec<_>>()))
            .1,
    );
    row(
        "clone 1000 Strings into Vec<String>",
        ALLOC.measure(|| black_box(words.clone())).1,
    );
    row(
        "borrow 1000 &str into Vec<&str>",
        ALLOC
            .measure(|| black_box(words.iter().map(String::as_str).collect::<Vec<&str>>()))
            .1,
    );
    row(
        "String += in a loop (1000 pieces)",
        ALLOC
            .measure(|| {
                let mut s = String::new();
                for w in &words {
                    s += w;
                }
                black_box(s)
            })
            .1,
    );
    row(
        "words.concat() (pre-computes total length)",
        ALLOC.measure(|| black_box(words.concat())).1,
    );
    row(
        "format!(\"{a}-{b}\") once",
        ALLOC
            .measure(|| {
                let (a, b) = (black_box(1), black_box("x"));
                black_box(format!("{a}-{b}"))
            })
            .1,
    );
    row(
        "write! 1000 times into one reused String",
        ALLOC
            .measure(|| {
                let mut s = String::with_capacity(8 * 1024);
                for i in 0..1000 {
                    s.clear();
                    let _ = write!(s, "{i}");
                }
                black_box(s)
            })
            .1,
    );
    row(
        "HashMap<&str, usize> word count (100 distinct)",
        ALLOC
            .measure(|| {
                let mut m: HashMap<&str, usize> = HashMap::new();
                for w in &words {
                    *m.entry(w.as_str()).or_default() += 1;
                }
                black_box(m)
            })
            .1,
    );
    row(
        "HashMap<String, usize> with w.clone() keys",
        ALLOC
            .measure(|| {
                let mut m: HashMap<String, usize> = HashMap::new();
                for w in &words {
                    *m.entry(w.clone()).or_default() += 1;
                }
                black_box(m)
            })
            .1,
    );
    row(
        "Box<dyn Fn> x 1000",
        ALLOC
            .measure(|| {
                let v: Vec<Box<dyn Fn(u32) -> u32>> = (0..1000u32)
                    .map(|i| Box::new(move |x: u32| x + i) as Box<dyn Fn(u32) -> u32>)
                    .collect();
                black_box(v)
            })
            .1,
    );
    row(
        "Box<dyn Fn> x 1000, non-capturing closure (ZST)",
        ALLOC
            .measure(|| {
                let v: Vec<Box<dyn Fn(u32) -> u32>> = (0..1000u32)
                    .map(|_| Box::new(|x: u32| x + 1) as Box<dyn Fn(u32) -> u32>)
                    .collect();
                black_box(v)
            })
            .1,
    );
    row(
        "String::new() / Vec::<u8>::new() (no capacity)",
        ALLOC
            .measure(|| black_box((String::new(), Vec::<u8>::new())))
            .1,
    );
}
