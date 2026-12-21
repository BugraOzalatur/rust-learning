//! O(1) LRU list with per-entry expiry, stored in a slab (`Vec`) with index links.
//!
//! A doubly linked list with `Box`/`Rc` pointers fights the borrow checker; indices into a
//! `Vec` give the same O(1) operations in safe code, with better cache locality and one
//! allocation for the whole list. Freed slots are reused through a free list.

use std::collections::HashMap;
use std::hash::Hash;
use std::time::Instant;

const NIL: usize = usize::MAX;

#[derive(Debug)]
struct Node<K, V> {
    key: K,
    value: V,
    expires: Instant,
    prev: usize,
    next: usize,
}

/// LRU map. Most recently used at `head`, eviction from `tail`.
#[derive(Debug)]
pub struct Lru<K, V> {
    map: HashMap<K, usize>,
    nodes: Vec<Option<Node<K, V>>>,
    free: Vec<usize>,
    head: usize,
    tail: usize,
    capacity: usize,
}

/// Why an entry left the cache.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Removed {
    /// Capacity reached; least recently used dropped.
    Evicted,
    /// TTL passed.
    Expired,
}

impl<K: Hash + Eq + Clone, V> Lru<K, V> {
    /// Empty list holding at most `capacity` (≥ 1) entries.
    #[must_use]
    pub fn new(capacity: usize) -> Self {
        let capacity = capacity.max(1);
        Self {
            map: HashMap::with_capacity(capacity),
            nodes: Vec::with_capacity(capacity),
            free: Vec::new(),
            head: NIL,
            tail: NIL,
            capacity,
        }
    }

    /// Number of entries (including expired ones not yet removed).
    #[must_use]
    pub fn len(&self) -> usize {
        self.map.len()
    }

    /// True when empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    fn node(&self, i: usize) -> &Node<K, V> {
        self.nodes[i]
            .as_ref()
            .expect("linked index points to a live node")
    }

    fn node_mut(&mut self, i: usize) -> &mut Node<K, V> {
        self.nodes[i]
            .as_mut()
            .expect("linked index points to a live node")
    }

    fn unlink(&mut self, i: usize) {
        let (prev, next) = {
            let n = self.node(i);
            (n.prev, n.next)
        };
        if prev == NIL {
            self.head = next;
        } else {
            self.node_mut(prev).next = next;
        }
        if next == NIL {
            self.tail = prev;
        } else {
            self.node_mut(next).prev = prev;
        }
    }

    fn push_front(&mut self, i: usize) {
        let old = self.head;
        {
            let n = self.node_mut(i);
            n.prev = NIL;
            n.next = old;
        }
        if old == NIL {
            self.tail = i;
        } else {
            self.node_mut(old).prev = i;
        }
        self.head = i;
    }

    fn remove_index(&mut self, i: usize) -> Node<K, V> {
        self.unlink(i);
        let node = self.nodes[i].take().expect("live node");
        self.map.remove(&node.key);
        self.free.push(i);
        node
    }

    /// Returns the value if present and not expired at `now`, marking it most recently used.
    /// An expired entry is removed and reported.
    pub fn get(&mut self, key: &K, now: Instant) -> (Option<&V>, Option<Removed>) {
        let Some(&i) = self.map.get(key) else {
            return (None, None);
        };
        if self.node(i).expires <= now {
            self.remove_index(i);
            return (None, Some(Removed::Expired));
        }
        self.unlink(i);
        self.push_front(i);
        (Some(&self.node(i).value), None)
    }

    /// Inserts or replaces; returns what had to be evicted to make room.
    pub fn insert(&mut self, key: K, value: V, expires: Instant) -> Option<Removed> {
        if let Some(&i) = self.map.get(&key) {
            let n = self.node_mut(i);
            n.value = value;
            n.expires = expires;
            self.unlink(i);
            self.push_front(i);
            return None;
        }
        let mut removed = None;
        if self.map.len() >= self.capacity {
            let lru = self.tail;
            self.remove_index(lru);
            removed = Some(Removed::Evicted);
        }
        let node = Node {
            key: key.clone(),
            value,
            expires,
            prev: NIL,
            next: NIL,
        };
        let i = if let Some(i) = self.free.pop() {
            self.nodes[i] = Some(node);
            i
        } else {
            self.nodes.push(Some(node));
            self.nodes.len() - 1
        };
        self.map.insert(key, i);
        self.push_front(i);
        removed
    }

    /// Removes a key.
    pub fn remove(&mut self, key: &K) -> Option<V> {
        let i = *self.map.get(key)?;
        Some(self.remove_index(i).value)
    }

    /// Removes up to `max` expired entries, scanning from the LRU end; returns how many.
    /// Bounded work keeps lock hold times short. Expired entries that were recently used
    /// may be missed by this scan; lazy expiry on `get` covers them.
    pub fn sweep(&mut self, now: Instant, max: usize) -> usize {
        let mut removed = 0;
        let mut i = self.tail;
        let mut visited = 0;
        while i != NIL && removed < max && visited < max.saturating_mul(4) {
            let prev = self.node(i).prev;
            if self.node(i).expires <= now {
                self.remove_index(i);
                removed += 1;
            }
            visited += 1;
            i = prev;
        }
        removed
    }

    /// Keys from most to least recently used (tests and debugging).
    pub fn keys_mru(&self) -> Vec<K> {
        let mut out = Vec::with_capacity(self.len());
        let mut i = self.head;
        while i != NIL {
            out.push(self.node(i).key.clone());
            i = self.node(i).next;
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn lru_eviction_order() {
        let mut l: Lru<u32, u32> = Lru::new(3);
        let far = Instant::now() + Duration::from_secs(60);
        let now = Instant::now();
        for k in 1..=3 {
            l.insert(k, k, far);
        }
        assert!(l.get(&1, now).0.is_some()); // 1 becomes most recent
        assert_eq!(l.insert(4, 4, far), Some(Removed::Evicted)); // evicts 2 (least recent)
        assert_eq!(l.keys_mru(), [4, 1, 3]);
        assert_eq!(l.remove(&1), Some(1));
        l.insert(5, 5, far);
        assert_eq!(l.keys_mru(), [5, 4, 3]);
        assert_eq!(
            l.nodes.len(),
            3,
            "evicted and removed slots are reused: the slab never exceeds capacity"
        );
    }
}
