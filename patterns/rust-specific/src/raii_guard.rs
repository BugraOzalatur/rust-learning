//! # RAII guards
//!
//! **Problem.** A resource or a temporary state change must be undone on
//! *every* exit path: normal return, early `?` return and panic unwinding.
//! Manual cleanup calls are easy to miss on some paths.
//!
//! **Solution.** A guard value does the setup in its constructor and the
//! teardown in `Drop`. `MutexGuard`, `File` and `tempfile::TempDir` work the same way.
//!
//! **Caveats.**
//! * `Drop` cannot return errors. Offer an explicit `finish(self) -> Result`
//!   for fallible cleanup, such as flushing, and keep `Drop` as a best-effort fallback.
//! * Destructors do not run on `std::process::exit`, on `panic = "abort"`,
//!   or for values leaked with `mem::forget`. Leaking is safe in Rust, so
//!   soundness must never *depend* on a destructor running (Nomicon, "Leaking").
//! * Bind the guard to a name. `let _ = guard();` drops it immediately;
//!   `let _guard = guard();` keeps it alive until the end of the scope.

use std::cell::RefCell;

/// Records events so tests can observe ordering.
pub type Log = RefCell<Vec<String>>;

/// Restores a value when dropped, like a "scope guard".
#[derive(Debug)]
pub struct Restore<'a, T: Clone> {
    slot: &'a RefCell<T>,
    original: Option<T>,
}

impl<'a, T: Clone> Restore<'a, T> {
    /// Temporarily sets `slot` to `value`; the old value comes back on drop.
    pub fn set(slot: &'a RefCell<T>, value: T) -> Self {
        let original = slot.replace(value);
        Self {
            slot,
            original: Some(original),
        }
    }

    /// Keeps the new value: disarms the guard.
    pub fn commit(mut self) {
        self.original = None;
    }
}

impl<T: Clone> Drop for Restore<'_, T> {
    fn drop(&mut self) {
        if let Some(original) = self.original.take() {
            *self.slot.borrow_mut() = original;
        }
    }
}

/// A transaction-like guard with an explicit, fallible `commit` and an automatic rollback.
#[derive(Debug)]
pub struct Transaction<'a> {
    log: &'a Log,
    done: bool,
}

impl<'a> Transaction<'a> {
    /// Begins a transaction.
    pub fn begin(log: &'a Log) -> Self {
        log.borrow_mut().push("BEGIN".into());
        Self { log, done: false }
    }

    /// Commits. Fallible operations belong here, not in `Drop`.
    ///
    /// # Errors
    /// Returns an error when `fail` is true (simulates a failed commit).
    pub fn commit(mut self, fail: bool) -> Result<(), &'static str> {
        self.done = true;
        if fail {
            self.log.borrow_mut().push("COMMIT FAILED".into());
            return Err("commit failed");
        }
        self.log.borrow_mut().push("COMMIT".into());
        Ok(())
    }
}

impl Drop for Transaction<'_> {
    fn drop(&mut self) {
        if !self.done {
            self.log.borrow_mut().push("ROLLBACK".into());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn do_work(log: &Log, fail_early: bool) -> Result<(), &'static str> {
        let tx = Transaction::begin(log);
        if fail_early {
            return Err("validation failed"); // tx dropped here -> ROLLBACK
        }
        tx.commit(false)
    }

    #[test]
    fn rollback_on_early_return() {
        let log = Log::default();
        assert!(do_work(&log, true).is_err());
        assert_eq!(*log.borrow(), ["BEGIN", "ROLLBACK"]);
    }

    #[test]
    fn commit_disarms_rollback() {
        let log = Log::default();
        do_work(&log, false).unwrap();
        assert_eq!(*log.borrow(), ["BEGIN", "COMMIT"]);
    }

    #[test]
    fn rollback_on_panic() {
        let log = Log::default();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _tx = Transaction::begin(&log);
            panic!("boom");
        }));
        assert!(result.is_err());
        assert_eq!(*log.borrow(), ["BEGIN", "ROLLBACK"]);
    }

    #[test]
    fn restore_guard() {
        let level = RefCell::new("info");
        {
            let _g = Restore::set(&level, "debug");
            assert_eq!(*level.borrow(), "debug");
        }
        assert_eq!(*level.borrow(), "info");

        Restore::set(&level, "warn").commit();
        assert_eq!(*level.borrow(), "warn");
    }
}
