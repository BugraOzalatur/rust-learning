//! Installs `CountingAlloc` for this test binary only. A single `#[test]` keeps other test
//! threads from allocating concurrently and polluting the counts.

use unsafe_rust::counting_alloc::CountingAlloc;

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc::new();

#[test]
fn counts_are_exact_for_simple_cases() {
    // Pure iterator arithmetic: no allocation.
    let (sum, s) = ALLOC.measure(|| (0..1000u64).map(|x| x * x).sum::<u64>());
    assert_eq!(sum, 332_833_500);
    assert_eq!(s.allocs, 0);

    // One allocation of exactly the requested size, freed inside the closure.
    let (_, s) = ALLOC.measure(|| drop(std::hint::black_box(Vec::<u64>::with_capacity(100))));
    assert_eq!((s.allocs, s.deallocs, s.bytes), (1, 1, 800));
    assert_eq!(s.live_bytes, 0, "nothing leaked");

    // Pre-sized: one allocation, never reallocated.
    let (v, s) = ALLOC.measure(|| {
        let mut v = Vec::with_capacity(1000);
        v.extend(0..1000u32);
        v
    });
    assert_eq!((s.allocs, s.reallocs), (1, 0));
    assert_eq!(s.live_bytes, 4000);
    drop(v);

    // Growing from empty: one alloc, then reallocs (the exact count is a std implementation detail).
    let (v, s) = ALLOC.measure(|| {
        let mut v = Vec::new();
        for i in 0..1000u32 {
            v.push(i);
        }
        v
    });
    assert_eq!(s.allocs, 1);
    assert!(s.reallocs >= 1);
    drop(v);
}
