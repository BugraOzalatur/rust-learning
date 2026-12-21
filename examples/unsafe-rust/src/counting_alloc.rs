//! A global allocator wrapper that counts allocations (T-034).
//!
//! Install it in a **binary or integration test** (never from a library):
//!
//! ```ignore
//! use unsafe_rust::counting_alloc::CountingAlloc;
//! #[global_allocator]
//! static ALLOC: CountingAlloc = CountingAlloc::new();
//! ```

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

// ANCHOR: counting
/// Wraps the system allocator and records counts and bytes. Counters use
/// `Relaxed`: they are statistics, and no other memory is published through them.
#[derive(Debug)]
pub struct CountingAlloc {
    allocs: AtomicUsize,
    deallocs: AtomicUsize,
    reallocs: AtomicUsize,
    bytes: AtomicUsize,
    live_bytes: AtomicUsize,
    peak_bytes: AtomicUsize,
}

/// A snapshot of the counters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Stats {
    /// Calls to `alloc`/`alloc_zeroed`.
    pub allocs: usize,
    /// Calls to `dealloc`.
    pub deallocs: usize,
    /// Calls to `realloc`.
    pub reallocs: usize,
    /// Total bytes requested by `alloc` and by growing `realloc`s.
    pub bytes: usize,
    /// Bytes currently allocated.
    pub live_bytes: usize,
    /// Highest `live_bytes` seen.
    pub peak_bytes: usize,
}

impl Default for CountingAlloc {
    fn default() -> Self {
        Self::new()
    }
}

impl CountingAlloc {
    /// `const`, so it can initialize a `static`.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            allocs: AtomicUsize::new(0),
            deallocs: AtomicUsize::new(0),
            reallocs: AtomicUsize::new(0),
            bytes: AtomicUsize::new(0),
            live_bytes: AtomicUsize::new(0),
            peak_bytes: AtomicUsize::new(0),
        }
    }

    /// Current counter values.
    pub fn stats(&self) -> Stats {
        Stats {
            allocs: self.allocs.load(Relaxed),
            deallocs: self.deallocs.load(Relaxed),
            reallocs: self.reallocs.load(Relaxed),
            bytes: self.bytes.load(Relaxed),
            live_bytes: self.live_bytes.load(Relaxed),
            peak_bytes: self.peak_bytes.load(Relaxed),
        }
    }

    /// Runs `f` and returns the counter deltas it caused. Allocations by other
    /// threads during `f` are counted too, so measure single-threaded code.
    pub fn measure<R>(&self, f: impl FnOnce() -> R) -> (R, Stats) {
        self.peak_bytes
            .store(self.live_bytes.load(Relaxed), Relaxed);
        let before = self.stats();
        let out = f();
        let after = self.stats();
        let delta = Stats {
            allocs: after.allocs - before.allocs,
            deallocs: after.deallocs - before.deallocs,
            reallocs: after.reallocs - before.reallocs,
            bytes: after.bytes - before.bytes,
            live_bytes: after.live_bytes.saturating_sub(before.live_bytes),
            peak_bytes: after.peak_bytes.saturating_sub(before.live_bytes),
        };
        (out, delta)
    }

    fn on_alloc(&self, size: usize) {
        self.bytes.fetch_add(size, Relaxed);
        let live = self.live_bytes.fetch_add(size, Relaxed) + size;
        self.peak_bytes.fetch_max(live, Relaxed);
    }
}

// SAFETY: every method forwards to `System` with exactly the arguments it received, so the
// `GlobalAlloc` contract (valid, unique, correctly aligned blocks; dealloc with the same layout)
// is upheld by `System`. The bookkeeping never allocates (atomics only), so there is no
// re-entrancy into the allocator, and it never panics.
unsafe impl GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: the caller upholds `GlobalAlloc::alloc`'s contract (non-zero size); forwarded as is.
        let p = unsafe { System.alloc(layout) };
        if !p.is_null() {
            self.allocs.fetch_add(1, Relaxed);
            self.on_alloc(layout.size());
        }
        p
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        // SAFETY: as for `alloc`.
        let p = unsafe { System.alloc_zeroed(layout) };
        if !p.is_null() {
            self.allocs.fetch_add(1, Relaxed);
            self.on_alloc(layout.size());
        }
        p
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: the caller guarantees `ptr` came from this allocator with `layout`; since every
        // allocation was forwarded to `System`, it came from `System` with that layout.
        unsafe { System.dealloc(ptr, layout) };
        self.deallocs.fetch_add(1, Relaxed);
        self.live_bytes.fetch_sub(layout.size(), Relaxed);
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        // SAFETY: the caller upholds `realloc`'s contract (ptr/layout from this allocator,
        // non-zero new size that doesn't overflow); forwarded unchanged to `System`.
        let p = unsafe { System.realloc(ptr, layout, new_size) };
        if !p.is_null() {
            self.reallocs.fetch_add(1, Relaxed);
            let old = layout.size();
            if new_size > old {
                self.on_alloc(new_size - old);
            } else {
                self.live_bytes.fetch_sub(old - new_size, Relaxed);
            }
        }
        p
    }
}
// ANCHOR_END: counting
