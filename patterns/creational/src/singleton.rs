//! # Singleton alternatives
//!
//! **Problem.** Some data exists exactly once per process, for example a
//! compiled regex table, parsed static configuration or a metrics registry.
//!
//! **Prefer, in order:**
//! 1. **Pass it explicitly.** Construct it in `main` and hand out `&T` or
//!    `Arc<T>`. This is testable, has no hidden coupling and supports
//!    multiple instances in tests.
//! 2. **`std::sync::LazyLock`** (stable since Rust 1.80) for immutable data
//!    computed on first use.
//! 3. **`std::sync::OnceLock`** when the value is initialized from runtime
//!    input, exactly once.
//!
//! **Avoid** `static mut` (every access is `unsafe`, and data races are
//! undefined behaviour) and global *mutable* state behind a `Mutex` used
//! as a substitute for passing dependencies. Both make tests order-dependent.

use std::collections::HashMap;
use std::sync::{LazyLock, OnceLock};

/// Immutable lookup table, built on first access, thread-safely.
pub static HTTP_REASONS: LazyLock<HashMap<u16, &'static str>> = LazyLock::new(|| {
    HashMap::from([
        (200, "OK"),
        (404, "Not Found"),
        (500, "Internal Server Error"),
    ])
});

static INSTANCE_NAME: OnceLock<String> = OnceLock::new();

/// Sets the instance name once (e.g. from CLI args in `main`).
///
/// # Errors
/// Returns the rejected value if the name was already set.
pub fn init_instance_name(name: String) -> Result<(), String> {
    INSTANCE_NAME.set(name)
}

/// Reads the instance name, if it was set.
#[must_use]
pub fn instance_name() -> Option<&'static str> {
    INSTANCE_NAME.get().map(String::as_str)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lazy_table() {
        assert_eq!(HTTP_REASONS.get(&404), Some(&"Not Found"));
    }

    #[test]
    fn once_lock_sets_exactly_once() {
        // This is the only test that touches INSTANCE_NAME, so test order doesn't matter.
        assert!(init_instance_name("worker-1".into()).is_ok());
        assert_eq!(
            init_instance_name("worker-2".into()),
            Err("worker-2".into())
        );
        assert_eq!(instance_name(), Some("worker-1"));
    }
}
