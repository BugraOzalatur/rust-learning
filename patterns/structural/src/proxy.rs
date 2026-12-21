//! # Proxy
//!
//! **Problem.** Control access to an object: load it lazily, cache expensive
//! results, enforce permissions, or count calls, all without changing the
//! object or its callers.
//!
//! **Rust idiom.** A wrapper with the same interface. Std has several
//! ready-made proxies: `LazyLock`/`OnceLock` (lazy init), `Rc`/`Arc` (shared
//! ownership), `MutexGuard` (access control), `Cow` (copy on write).
//!
//! **Watch out:** a caching proxy needs an invalidation policy (TTL, size
//! bound). An unbounded cache is a memory leak.

use std::cell::RefCell;
use std::collections::HashMap;

/// The subject interface.
pub trait Geocoder {
    /// Resolves an address to coordinates (lat, lon) in micro-degrees.
    fn lookup(&self, address: &str) -> Option<(i64, i64)>;
}

/// The "expensive" real subject (a fake that counts calls).
#[derive(Debug, Default)]
pub struct RemoteGeocoder {
    /// Number of (simulated) network calls.
    pub calls: RefCell<u32>,
}

impl Geocoder for RemoteGeocoder {
    fn lookup(&self, address: &str) -> Option<(i64, i64)> {
        *self.calls.borrow_mut() += 1;
        (address == "Ankara").then_some((39_933_363, 32_859_742))
    }
}

/// Caching proxy with a size bound. When full, it empties the cache. That is crude
/// but bounded; use an LRU crate for better hit rates.
#[derive(Debug)]
pub struct CachingGeocoder<G> {
    inner: G,
    cache: RefCell<HashMap<String, Option<(i64, i64)>>>,
    capacity: usize,
}

impl<G: Geocoder> CachingGeocoder<G> {
    /// Wraps `inner`, caching up to `capacity` addresses (negative results included).
    pub fn new(inner: G, capacity: usize) -> Self {
        Self {
            inner,
            cache: RefCell::new(HashMap::new()),
            capacity,
        }
    }

    /// The wrapped subject.
    pub fn inner(&self) -> &G {
        &self.inner
    }
}

impl<G: Geocoder> Geocoder for CachingGeocoder<G> {
    fn lookup(&self, address: &str) -> Option<(i64, i64)> {
        if let Some(hit) = self.cache.borrow().get(address) {
            return *hit;
        }
        let result = self.inner.lookup(address);
        let mut cache = self.cache.borrow_mut();
        if cache.len() >= self.capacity {
            cache.clear();
        }
        cache.insert(address.to_owned(), result);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caches_hits_and_misses_within_bound() {
        let g = CachingGeocoder::new(RemoteGeocoder::default(), 2);
        assert!(g.lookup("Ankara").is_some());
        assert!(g.lookup("Ankara").is_some());
        assert!(g.lookup("Nowhere").is_none());
        assert!(g.lookup("Nowhere").is_none()); // negative result cached too
        assert_eq!(*g.inner().calls.borrow(), 2);
        g.lookup("Third"); // exceeds capacity → cache cleared, then refilled
        assert!(g.cache.borrow().len() <= 2);
    }
}
