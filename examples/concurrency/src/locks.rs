//! Mutex, RwLock, lock ordering (deadlock avoidance) and poisoning.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError, RwLock};

// ANCHOR: lock_ordering
/// A bank account guarded by its own mutex.
#[derive(Debug)]
pub struct Account {
    id: u32,
    balance: Mutex<i64>,
}

/// Why a transfer failed.
#[derive(Debug, PartialEq, Eq)]
pub enum TransferError {
    /// The source account doesn't hold enough money.
    InsufficientFunds,
    /// Source and destination are the same account.
    SameAccount,
}

impl Account {
    /// Opens an account.
    #[must_use]
    pub fn new(id: u32, balance: i64) -> Self {
        Self {
            id,
            balance: Mutex::new(balance),
        }
    }

    /// Current balance.
    pub fn balance(&self) -> i64 {
        *lock(&self.balance)
    }
}

/// Moves `amount` between two accounts atomically.
///
/// **Deadlock avoidance by global lock ordering.** If thread A locks `x` then
/// `y` while thread B locks `y` then `x`, each can wait for the other forever.
/// Always acquiring locks in the same global order (here: by account id)
/// makes such a cycle impossible.
///
/// # Errors
/// [`TransferError`] if funds are insufficient or both accounts are the same.
pub fn transfer(from: &Account, to: &Account, amount: i64) -> Result<(), TransferError> {
    if from.id == to.id {
        return Err(TransferError::SameAccount); // locking the same mutex twice would deadlock
    }
    let (first, second) = if from.id < to.id {
        (from, to)
    } else {
        (to, from)
    };
    let mut a = lock(&first.balance);
    let mut b = lock(&second.balance);
    let (src, dst) = if from.id < to.id {
        (&mut *a, &mut *b)
    } else {
        (&mut *b, &mut *a)
    };
    if *src < amount {
        return Err(TransferError::InsufficientFunds);
    }
    *src -= amount;
    *dst += amount;
    Ok(())
}
// ANCHOR_END: lock_ordering

// ANCHOR: poison
/// Locks a mutex, recovering from poisoning.
///
/// A mutex is *poisoned* when a thread panicked while holding it, because the
/// data may be half-updated. Recovering is right only if every critical
/// section keeps the data valid even when it stops part-way. Each update
/// here is a single `+=`/`-=` on an `i64`, so that holds. Otherwise,
/// propagate the poison as an error or panic.
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}
// ANCHOR_END: poison

// ANCHOR: rwlock
/// A read-mostly registry. Many readers may hold the lock at once; a writer
/// gets exclusive access. Whether this beats a `Mutex` depends on the
/// read/write ratio, the critical-section length and the platform, so measure.
/// For rarely-changing config, swapping an `Arc<Config>` (the `arc-swap` crate)
/// avoids reader locking altogether.
#[derive(Debug, Default)]
pub struct Registry {
    inner: RwLock<HashMap<String, String>>,
}

impl Registry {
    /// Reads a value. The guard is dropped before returning: never hand guards out widely.
    pub fn get(&self, key: &str) -> Option<String> {
        self.inner
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(key)
            .cloned()
    }

    /// Writes a value.
    pub fn set(&self, key: impl Into<String>, value: impl Into<String>) {
        self.inner
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(key.into(), value.into());
    }
}
// ANCHOR_END: rwlock

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread;

    #[test]
    fn opposite_direction_transfers_do_not_deadlock_and_conserve_money() {
        let a = Account::new(1, 1_000_000);
        let b = Account::new(2, 1_000_000);
        thread::scope(|s| {
            for i in 0..8 {
                let (a, b) = (&a, &b);
                s.spawn(move || {
                    for _ in 0..2_000 {
                        // Half the threads go a→b, half b→a: the classic deadlock setup.
                        let r = if i % 2 == 0 {
                            transfer(a, b, 1)
                        } else {
                            transfer(b, a, 1)
                        };
                        assert!(r.is_ok());
                    }
                });
            }
        });
        assert_eq!(a.balance() + b.balance(), 2_000_000);
        assert_eq!(a.balance(), 1_000_000, "equal traffic both ways");
    }

    #[test]
    fn transfer_errors() {
        let a = Account::new(1, 10);
        let b = Account::new(2, 0);
        assert_eq!(transfer(&a, &b, 11), Err(TransferError::InsufficientFunds));
        assert_eq!(transfer(&a, &a, 1), Err(TransferError::SameAccount));
        assert_eq!(transfer(&b, &a, 0), Ok(()));
        assert_eq!((a.balance(), b.balance()), (10, 0));
    }

    #[test]
    fn poisoned_lock_is_recovered() {
        let acct = Account::new(7, 5);
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _g = acct.balance.lock().unwrap();
            panic!("panic while holding the lock");
        }));
        assert!(acct.balance.is_poisoned());
        assert_eq!(acct.balance(), 5);
    }

    #[test]
    fn registry_concurrent_readers_and_writer() {
        let r = Registry::default();
        thread::scope(|s| {
            s.spawn(|| (0..100).for_each(|i| r.set(format!("k{i}"), i.to_string())));
            for _ in 0..4 {
                s.spawn(|| {
                    for i in 0..100 {
                        if let Some(v) = r.get(&format!("k{i}")) {
                            assert_eq!(v, i.to_string()); // never a torn or wrong value
                        }
                    }
                });
            }
        });
        assert_eq!(r.get("k99").as_deref(), Some("99"));
    }
}
