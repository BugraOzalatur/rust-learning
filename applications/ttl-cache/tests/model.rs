//! Property test: a single-shard cache behaves like a reference LRU model.
use proptest::prelude::*;
use std::collections::VecDeque;
use std::time::Duration;
use ttl_cache::Cache;

#[derive(Debug, Clone)]
enum Op {
    Insert(u8, u32),
    Get(u8),
    Remove(u8),
}

proptest! {
    #[test]
    fn matches_reference_lru(cap in 1usize..6, ops in proptest::collection::vec(prop_oneof![
        (0u8..10, any::<u32>()).prop_map(|(k, v)| Op::Insert(k, v)),
        (0u8..10).prop_map(Op::Get),
        (0u8..10).prop_map(Op::Remove),
    ], 1..100)) {
        let cache: Cache<u8, u32> = Cache::new(cap, 1, Duration::from_secs(3600));
        let mut model: VecDeque<(u8, u32)> = VecDeque::new(); // front = most recent
        for op in ops {
            match op {
                Op::Insert(k, v) => {
                    cache.insert(k, v);
                    model.retain(|(mk, _)| *mk != k);
                    model.push_front((k, v));
                    model.truncate(cap);
                }
                Op::Get(k) => {
                    let expected = model.iter().position(|(mk, _)| *mk == k).map(|i| {
                        let e = model.remove(i).expect("index valid");
                        model.push_front(e);
                        e.1
                    });
                    prop_assert_eq!(cache.get(&k), expected);
                }
                Op::Remove(k) => {
                    let expected = model.iter().position(|(mk, _)| *mk == k).and_then(|i| model.remove(i)).map(|e| e.1);
                    prop_assert_eq!(cache.remove(&k), expected);
                }
            }
            prop_assert_eq!(cache.len(), model.len());
        }
    }
}
