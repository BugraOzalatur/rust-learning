//! # Factory
//!
//! **Problem.** The concrete implementation is chosen at runtime, for
//! example from configuration, and callers should not depend on that choice.
//!
//! **Rust idiom.** A plain function that matches on input. Return an **enum**
//! when the set of implementations is closed and owned by you: no
//! allocation, exhaustive matching. Return **`Box<dyn Trait>`** when the set
//! is open (plugins, downstream crates).
//!
//! **Abstract Factory** (families of related objects) is rarely needed in
//! Rust. A trait with associated types, or a struct of constructor closures,
//! covers the cases where it appears in Java or C#.
//!
//! **Avoid** factory *classes* with no state; a free function is simpler.

use std::collections::HashMap;

/// Storage backend abstraction (open set → trait object).
pub trait Store: Send + Sync {
    /// Reads a value.
    fn get(&self, key: &str) -> Option<String>;
    /// Writes a value.
    fn put(&mut self, key: &str, value: String);
    /// Human-readable backend name.
    fn name(&self) -> &'static str;
}

/// In-memory implementation.
#[derive(Debug, Default)]
pub struct MemoryStore(HashMap<String, String>);

impl Store for MemoryStore {
    fn get(&self, key: &str) -> Option<String> {
        self.0.get(key).cloned()
    }
    fn put(&mut self, key: &str, value: String) {
        self.0.insert(key.to_owned(), value);
    }
    fn name(&self) -> &'static str {
        "memory"
    }
}

/// Discards writes. Useful for dry runs.
#[derive(Debug, Default)]
pub struct NullStore;

impl Store for NullStore {
    fn get(&self, _key: &str) -> Option<String> {
        None
    }
    fn put(&mut self, _key: &str, _value: String) {}
    fn name(&self) -> &'static str {
        "null"
    }
}

/// Unknown backend name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnknownBackend(pub String);

/// The factory: one function, no class hierarchy.
///
/// # Errors
/// [`UnknownBackend`] when `kind` is not recognized.
pub fn make_store(kind: &str) -> Result<Box<dyn Store>, UnknownBackend> {
    match kind {
        "memory" => Ok(Box::new(MemoryStore::default())),
        "null" => Ok(Box::new(NullStore)),
        other => Err(UnknownBackend(other.to_owned())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn factory_selects_backend() {
        let mut s = make_store("memory").unwrap();
        s.put("k", "v".into());
        assert_eq!(s.get("k").as_deref(), Some("v"));
        assert_eq!(s.name(), "memory");

        let mut n = make_store("null").unwrap();
        n.put("k", "v".into());
        assert_eq!(n.get("k"), None);

        assert_eq!(
            make_store("redis").err(),
            Some(UnknownBackend("redis".into()))
        );
    }
}
