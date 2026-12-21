# ttl-cache (advanced): sharded LRU cache with TTL

Library crate (plus a contention benchmark example).

```rust,ignore
let cache: Cache<String, Arc<User>> = Cache::new(10_000, 16, Duration::from_secs(60));
let user = cache.get_or_load(&id, || db.load_user(&id))?;   // loader runs once per key
```

## Algorithms

| Part | How | Cost |
|---|---|---|
| LRU order | Doubly linked list stored in a `Vec` slab with `usize` links + free list (no `unsafe`, no `Rc<RefCell>`) | `get`/`insert`/`remove` O(1) |
| Lookup | `HashMap<K, slot>` per shard | O(1) expected |
| Sharding | `RandomState` hash, masked to a power-of-two shard count; each shard has its own `Mutex` | contention ÷ shards (when keys are spread) |
| Expiry | Lazy on `get`; `sweep(max)` scans from the LRU end with bounded work | `sweep` O(max) per shard |
| Single-flight | Per-shard map of in-flight loads; followers wait on a `Condvar`; a failed load is retried by a follower | one backend call per key per miss burst |

**Memory:** about `capacity × (size_of K×2 + size_of V + ~48 bytes)`: the key lives in both the
map and the node. The slab never exceeds `capacity` slots (freed slots are reused; tested).
**Capacity is per shard** (`ceil(capacity / shards)`), so a skewed key distribution evicts
earlier than a global LRU would. That's the price of sharding.

## Failure modes

- Loader panics: a drop guard completes the in-flight entry during unwinding, so followers
  retry instead of hanging (tested: one thread panics, the other three get the reloaded value).
- Expired entries nobody reads stay in memory until `sweep` reaches them or capacity evicts them.
- Clock: `Instant` is monotonic, so wall-clock jumps don't affect TTLs.
- Hash flooding: `RandomState` (SipHash, random keys) makes shard targeting impractical.

## Measurements

`cargo run --release -p ttl-cache --example contention`: Apple M5, 10 threads (all cores),
rustc 1.100.1, 1 M operations per thread, 90% `get` / 10% `insert` over 100 000 keys,
xorshift key choice. Two consecutive runs:

| Shards | Run 1 (ops/s) | Run 2 (ops/s) |
|---|---|---|
| 1 | 4 019 320 | 4 068 628 |
| 4 | 4 859 160 | 4 919 702 |
| 16 | 8 580 849 | 8 744 896 |
| 64 | 13 628 649 | 13 022 793 |

64 shards gave ~3.2–3.4× the single-lock throughput here. Note that `get` takes the shard's
`Mutex` (it reorders the LRU list), so even read-only workloads contend. Designs that avoid
this (sampled or approximate LRU, CLOCK, the `moka` crate's TinyLFU) trade exactness for
scalability.

## Testing

Unit tests for TTL (manual clock: an injected closure, no sleeping), LRU order and slot reuse,
single-flight (16 threads, exactly 1 load) and loader failure (exactly one error, one retry);
a property test against a reference `VecDeque` LRU model.

Alternatives: `moka` (concurrent, TinyLFU, async), `quick_cache`, `lru` (single-threaded).
