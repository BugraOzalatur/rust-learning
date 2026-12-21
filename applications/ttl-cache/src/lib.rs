//! Sharded in-memory cache with TTL and LRU eviction.
//!
//! - **Sharding:** keys are spread over `N` independently locked LRU lists, so threads touching
//!   different keys rarely contend for the same lock.
//! - **Expiry:** lazy (an expired entry is removed when read) plus [`Cache::sweep`], which does
//!   bounded work per call so no lock is held for long.
//! - **Single-flight:** [`Cache::get_or_load`] runs the loader once per key even when many
//!   threads miss at the same time (no thundering herd on a cold or expired key).
//! - **Clock:** injectable (`with_clock`) so TTL behaviour is tested without sleeping.
//!
//! Values are returned by clone: store `Arc<T>` for large values.

pub mod lru;

use lru::{Lru, Removed};
use std::collections::HashMap;
use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hash};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

type Clock = Arc<dyn Fn() -> Instant + Send + Sync>;

/// Counters (relaxed atomics; approximate under concurrency, exact when quiescent).
#[derive(Debug, Default)]
pub struct Stats {
    /// Successful lookups.
    pub hits: AtomicU64,
    /// Failed lookups (absent or expired).
    pub misses: AtomicU64,
    /// Entries dropped for capacity.
    pub evictions: AtomicU64,
    /// Entries dropped because their TTL passed.
    pub expirations: AtomicU64,
    /// Loader invocations by `get_or_load`.
    pub loads: AtomicU64,
}

/// A load in progress, shared by everyone waiting for the same key.
struct InFlight<V> {
    result: Mutex<Option<Option<V>>>, // None = still loading; Some(None) = loader failed
    done: Condvar,
}

/// Completes an in-flight load when dropped, on success, error and panic alike.
struct FlightGuard<'a, K: Hash + Eq, V> {
    shard: &'a Shard<K, V>,
    key: &'a K,
    flight: &'a InFlight<V>,
    value: Option<V>,
}

impl<K: Hash + Eq, V> Drop for FlightGuard<'_, K, V> {
    fn drop(&mut self) {
        *lock(&self.flight.result) = Some(self.value.take());
        lock(&self.shard.loading).remove(self.key);
        self.flight.done.notify_all();
    }
}

struct Shard<K, V> {
    lru: Mutex<Lru<K, V>>,
    loading: Mutex<HashMap<K, Arc<InFlight<V>>>>,
}

/// The cache.
pub struct Cache<K, V> {
    shards: Box<[Shard<K, V>]>,
    hasher: RandomState,
    ttl: Duration,
    clock: Clock,
    /// Counters.
    pub stats: Stats,
}

impl<K, V> std::fmt::Debug for Cache<K, V> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Cache")
            .field("shards", &self.shards.len())
            .field("ttl", &self.ttl)
            .field("stats", &self.stats)
            .finish_non_exhaustive()
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    // A panic while holding a shard lock can't leave the LRU links half-updated in a way we rely
    // on (all link updates complete before any call that could panic), so recovering is fine.
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl<K: Hash + Eq + Clone, V: Clone> Cache<K, V> {
    /// `capacity` entries in total (split across `shards`), each living for `ttl`.
    #[must_use]
    pub fn new(capacity: usize, shards: usize, ttl: Duration) -> Self {
        Self::with_clock(capacity, shards, ttl, Arc::new(Instant::now))
    }

    /// As [`Cache::new`] with a custom clock (tests).
    #[must_use]
    pub fn with_clock(capacity: usize, shards: usize, ttl: Duration, clock: Clock) -> Self {
        let n = shards.clamp(1, 1024).next_power_of_two();
        let per = capacity.div_ceil(n).max(1);
        let shards = (0..n)
            .map(|_| Shard {
                lru: Mutex::new(Lru::new(per)),
                loading: Mutex::new(HashMap::new()),
            })
            .collect();
        Self {
            shards,
            hasher: RandomState::new(),
            ttl,
            clock,
            stats: Stats::default(),
        }
    }

    fn shard(&self, key: &K) -> &Shard<K, V> {
        // Power-of-two shard count: mask instead of modulo. RandomState keeps the mapping
        // unpredictable, so an attacker can't aim every key at one shard.
        let h = self.hasher.hash_one(key);
        #[expect(clippy::cast_possible_truncation, reason = "masked to the shard count")]
        let i = (h as usize) & (self.shards.len() - 1);
        &self.shards[i]
    }

    fn note(&self, r: Option<Removed>) {
        match r {
            Some(Removed::Evicted) => self.stats.evictions.fetch_add(1, Ordering::Relaxed),
            Some(Removed::Expired) => self.stats.expirations.fetch_add(1, Ordering::Relaxed),
            None => 0,
        };
    }

    /// Looks up a live entry.
    pub fn get(&self, key: &K) -> Option<V> {
        let now = (self.clock)();
        let (v, removed) = {
            let mut lru = lock(&self.shard(key).lru);
            let (v, r) = lru.get(key, now);
            (v.cloned(), r)
        };
        self.note(removed);
        let counter = if v.is_some() {
            &self.stats.hits
        } else {
            &self.stats.misses
        };
        counter.fetch_add(1, Ordering::Relaxed);
        v
    }

    /// Inserts with the default TTL.
    pub fn insert(&self, key: K, value: V) {
        self.insert_ttl(key, value, self.ttl);
    }

    /// Inserts with a specific TTL.
    pub fn insert_ttl(&self, key: K, value: V, ttl: Duration) {
        let expires = (self.clock)() + ttl;
        let r = lock(&self.shard(&key).lru).insert(key, value, expires);
        self.note(r);
    }

    /// Removes a key.
    pub fn remove(&self, key: &K) -> Option<V> {
        lock(&self.shard(key).lru).remove(key)
    }

    /// Entries currently stored (expired ones included until removed).
    #[must_use]
    pub fn len(&self) -> usize {
        self.shards.iter().map(|s| lock(&s.lru).len()).sum()
    }

    /// True when no entries are stored.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Removes up to `max_per_shard` expired entries from each shard. Call periodically
    /// (e.g. from a background thread) to free memory held by keys nobody reads anymore.
    pub fn sweep(&self, max_per_shard: usize) -> usize {
        let now = (self.clock)();
        let n: usize = self
            .shards
            .iter()
            .map(|s| lock(&s.lru).sweep(now, max_per_shard))
            .sum();
        self.stats
            .expirations
            .fetch_add(n as u64, Ordering::Relaxed);
        n
    }

    /// Returns the cached value, or runs `load` **once** across all concurrent callers for
    /// this key and caches its result. If the loader returns `Err`, the error goes to the
    /// thread that ran it; waiting threads retry (one of them becomes the next loader).
    ///
    /// # Errors
    /// The loader's error, for the thread that ran it.
    pub fn get_or_load<E>(&self, key: &K, load: impl Fn() -> Result<V, E>) -> Result<V, E> {
        loop {
            if let Some(v) = self.get(key) {
                return Ok(v);
            }
            let shard = self.shard(key);
            let (flight, leader) = {
                let mut loading = lock(&shard.loading);
                match loading.get(key) {
                    Some(f) => (Arc::clone(f), false),
                    None => {
                        let f = Arc::new(InFlight {
                            result: Mutex::new(None),
                            done: Condvar::new(),
                        });
                        loading.insert(key.clone(), Arc::clone(&f));
                        (f, true)
                    }
                }
            };
            if leader {
                self.stats.loads.fetch_add(1, Ordering::Relaxed);
                // If `load` panics, the guard still completes the flight (as a failure) during
                // unwinding, so followers retry instead of waiting forever.
                let mut guard = FlightGuard {
                    shard,
                    key,
                    flight: &flight,
                    value: None,
                };
                // The loader runs with no cache lock held.
                let result = load();
                if let Ok(v) = &result {
                    self.insert(key.clone(), v.clone());
                    guard.value = Some(v.clone());
                }
                drop(guard);
                return result;
            }
            let guard = lock(&flight.result);
            let guard = flight
                .done
                .wait_while(guard, |r| r.is_none())
                .unwrap_or_else(PoisonError::into_inner);
            if let Some(Some(v)) = guard.as_ref() {
                return Ok(v.clone());
            }
            // Leader failed: loop and try again (possibly becoming the leader).
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicU64;

    fn manual_clock() -> (Clock, Arc<AtomicU64>) {
        let base = Instant::now();
        let offset_ms = Arc::new(AtomicU64::new(0));
        let o = Arc::clone(&offset_ms);
        (
            Arc::new(move || base + Duration::from_millis(o.load(Ordering::SeqCst))),
            offset_ms,
        )
    }

    #[test]
    fn ttl_expiry_is_lazy_and_swept() {
        let (clock, t) = manual_clock();
        let c: Cache<&str, u32> = Cache::with_clock(100, 4, Duration::from_secs(10), clock);
        c.insert("a", 1);
        c.insert_ttl("short", 2, Duration::from_secs(1));
        t.store(1_000, Ordering::SeqCst);
        assert_eq!(c.get(&"short"), None, "expires exactly at its deadline");
        assert_eq!(c.get(&"a"), Some(1));
        c.insert("b", 3);
        t.store(10_500, Ordering::SeqCst);
        assert_eq!(c.sweep(10), 1, "only `a` (inserted at t=0) has expired");
        assert_eq!(c.len(), 1);
        assert_eq!(c.stats.expirations.load(Ordering::Relaxed), 2);
    }

    #[test]
    fn single_flight_runs_loader_once() {
        let c = Arc::new(Cache::<u32, u64>::new(100, 8, Duration::from_secs(60)));
        let calls = Arc::new(AtomicU64::new(0));
        let threads: Vec<_> = (0..16)
            .map(|_| {
                let (c, calls) = (Arc::clone(&c), Arc::clone(&calls));
                std::thread::spawn(move || {
                    c.get_or_load(&7, || {
                        calls.fetch_add(1, Ordering::SeqCst);
                        std::thread::sleep(Duration::from_millis(50)); // slow backend
                        Ok::<_, ()>(42)
                    })
                })
            })
            .collect();
        for t in threads {
            assert_eq!(t.join().unwrap(), Ok(42));
        }
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn panicking_loader_does_not_strand_waiters() {
        let c = Arc::new(Cache::<u32, u32>::new(10, 1, Duration::from_secs(60)));
        let first = Arc::new(AtomicU64::new(0));
        let threads: Vec<_> = (0..4)
            .map(|_| {
                let (c, f) = (Arc::clone(&c), Arc::clone(&first));
                std::thread::spawn(move || {
                    c.get_or_load(&1, || {
                        std::thread::sleep(Duration::from_millis(20));
                        assert!(f.fetch_add(1, Ordering::SeqCst) != 0, "first loader panics");
                        Ok::<_, ()>(9)
                    })
                })
            })
            .collect();
        let results: Vec<_> = threads
            .into_iter()
            .map(std::thread::JoinHandle::join)
            .collect();
        assert_eq!(
            results.iter().filter(|r| r.is_err()).count(),
            1,
            "exactly one thread panicked"
        );
        assert!(
            results.into_iter().flatten().all(|r| r == Ok(9)),
            "the others got the reloaded value"
        );
    }

    #[test]
    fn failed_load_is_retried_by_waiters() {
        let c = Arc::new(Cache::<u32, u32>::new(10, 1, Duration::from_secs(60)));
        let attempts = Arc::new(AtomicU64::new(0));
        let threads: Vec<_> = (0..4)
            .map(|_| {
                let (c, a) = (Arc::clone(&c), Arc::clone(&attempts));
                std::thread::spawn(move || {
                    c.get_or_load(&1, || {
                        std::thread::sleep(Duration::from_millis(20));
                        if a.fetch_add(1, Ordering::SeqCst) == 0 {
                            Err("backend down")
                        } else {
                            Ok(5)
                        }
                    })
                })
            })
            .collect();
        let results: Vec<_> = threads.into_iter().map(|t| t.join().unwrap()).collect();
        assert_eq!(
            results.iter().filter(|r| r.is_err()).count(),
            1,
            "only the failing leader sees the error"
        );
        assert!(results.iter().filter(|r| r.is_ok()).all(|r| *r == Ok(5)));
        assert_eq!(
            attempts.load(Ordering::SeqCst),
            2,
            "one failure, then one successful reload"
        );
    }
}
