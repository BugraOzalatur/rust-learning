//! # Facade
//!
//! **Problem.** Callers must coordinate several subsystems in the right order
//! to do one common task.
//!
//! **Rust idiom.** A struct that owns the subsystems and exposes a few
//! task-level methods. Keep the subsystems public too (or `pub(crate)`), so
//! advanced callers aren't forced through the facade.
//!
//! **Drawback.** A facade that grows a method for every use case becomes a
//! "god object". Keep it to the common paths.

use std::collections::HashMap;

/// Subsystem: inventory.
#[derive(Debug, Default)]
pub struct Inventory(HashMap<String, u32>);

impl Inventory {
    /// Adds stock.
    pub fn add(&mut self, sku: &str, n: u32) {
        *self.0.entry(sku.to_owned()).or_default() += n;
    }
    /// Removes stock if enough is available.
    pub fn take(&mut self, sku: &str, n: u32) -> bool {
        match self.0.get_mut(sku) {
            Some(have) if *have >= n => {
                *have -= n;
                true
            }
            _ => false,
        }
    }
}

/// Subsystem: payments (a fake that rejects amounts over a limit).
#[derive(Debug)]
pub struct Payments {
    /// Largest accepted charge, in cents.
    pub limit: u64,
    /// Accepted charges, for inspection.
    pub charged: Vec<u64>,
}

impl Payments {
    /// Charges `cents`; `false` if declined.
    pub fn charge(&mut self, cents: u64) -> bool {
        if cents > self.limit {
            return false;
        }
        self.charged.push(cents);
        true
    }
    /// Reverses the last charge.
    pub fn refund_last(&mut self) {
        self.charged.pop();
    }
}

/// Why an order failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OrderError {
    /// Not enough stock.
    OutOfStock,
    /// The payment was declined; stock was restored.
    PaymentDeclined,
}

/// The facade: one call for the common "place an order" task, with correct ordering
/// and compensation.
#[derive(Debug)]
pub struct Shop {
    /// Still accessible for advanced use.
    pub inventory: Inventory,
    /// Still accessible for advanced use.
    pub payments: Payments,
}

impl Shop {
    /// Reserves stock, charges, and restores stock if the charge fails.
    ///
    /// # Errors
    /// [`OrderError`] describing which step failed.
    pub fn place_order(&mut self, sku: &str, qty: u32, unit_cents: u64) -> Result<(), OrderError> {
        if !self.inventory.take(sku, qty) {
            return Err(OrderError::OutOfStock);
        }
        if !self.payments.charge(unit_cents * u64::from(qty)) {
            self.inventory.add(sku, qty); // compensate
            return Err(OrderError::PaymentDeclined);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shop() -> Shop {
        let mut inventory = Inventory::default();
        inventory.add("book", 2);
        Shop {
            inventory,
            payments: Payments {
                limit: 5000,
                charged: vec![],
            },
        }
    }

    #[test]
    fn happy_path_and_failures_with_compensation() {
        let mut s = shop();
        assert_eq!(s.place_order("book", 1, 1500), Ok(()));
        assert_eq!(s.place_order("book", 5, 1500), Err(OrderError::OutOfStock));
        assert_eq!(
            s.place_order("book", 1, 9999),
            Err(OrderError::PaymentDeclined)
        );
        assert!(
            s.inventory.take("book", 1),
            "stock was restored after the declined payment"
        );
        assert_eq!(s.payments.charged, [1500]);
        s.payments.refund_last();
        assert!(s.payments.charged.is_empty());
    }
}
