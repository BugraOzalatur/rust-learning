//! Domain: types and rules only. No I/O, no clock, no framework.

// ANCHOR: domain
/// Stock-keeping unit: 3–16 uppercase ASCII letters, digits or `-`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Sku(String);

impl Sku {
    /// Validates a SKU.
    ///
    /// # Errors
    /// [`DomainError::InvalidSku`].
    pub fn parse(s: &str) -> Result<Self, DomainError> {
        let ok = (3..=16).contains(&s.len())
            && s.bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'-');
        if ok {
            Ok(Self(s.to_owned()))
        } else {
            Err(DomainError::InvalidSku(s.to_owned()))
        }
    }

    /// The SKU text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// 1–1000 units.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Quantity(u16);

impl Quantity {
    /// Validates a quantity.
    ///
    /// # Errors
    /// [`DomainError::InvalidQuantity`].
    pub fn new(n: u16) -> Result<Self, DomainError> {
        if (1..=1000).contains(&n) {
            Ok(Self(n))
        } else {
            Err(DomainError::InvalidQuantity(n))
        }
    }

    /// The number of units.
    #[must_use]
    pub fn get(self) -> u16 {
        self.0
    }
}

/// Order identifier, assigned by the repository.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct OrderId(pub u64);

/// Order lifecycle. Transitions are methods, so invalid ones are impossible to express.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// Placed, not yet shipped.
    Placed,
    /// Shipped; final.
    Shipped,
    /// Cancelled; final.
    Cancelled,
}

/// An order with at least one line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Order {
    /// Identifier.
    pub id: OrderId,
    lines: Vec<(Sku, Quantity)>,
    status: Status,
}

/// Rule violations. These are domain errors, not I/O errors.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DomainError {
    /// See [`Sku::parse`].
    #[error("invalid SKU {0:?}")]
    InvalidSku(String),
    /// See [`Quantity::new`].
    #[error("quantity {0} out of range 1..=1000")]
    InvalidQuantity(u16),
    /// An order needs at least one line.
    #[error("an order needs at least one line")]
    EmptyOrder,
    /// Transition not allowed from the current status.
    #[error("cannot {action} an order that is {from:?}")]
    InvalidTransition {
        /// Attempted action.
        action: &'static str,
        /// Current status.
        from: Status,
    },
}

impl Order {
    /// Creates a placed order. Duplicate SKUs are merged.
    ///
    /// # Errors
    /// [`DomainError::EmptyOrder`], or [`DomainError::InvalidQuantity`] if merging exceeds the limit.
    pub fn place(id: OrderId, lines: Vec<(Sku, Quantity)>) -> Result<Self, DomainError> {
        if lines.is_empty() {
            return Err(DomainError::EmptyOrder);
        }
        let mut merged: Vec<(Sku, Quantity)> = Vec::with_capacity(lines.len());
        for (sku, q) in lines {
            match merged.iter_mut().find(|(s, _)| *s == sku) {
                Some((_, existing)) => {
                    *existing = Quantity::new(existing.get().saturating_add(q.get()))?;
                }
                None => merged.push((sku, q)),
            }
        }
        Ok(Self {
            id,
            lines: merged,
            status: Status::Placed,
        })
    }

    /// Rebuilds an order from storage without re-running creation rules. Used only by adapters.
    #[must_use]
    pub fn restore(id: OrderId, lines: Vec<(Sku, Quantity)>, status: Status) -> Self {
        Self { id, lines, status }
    }

    /// Order lines.
    #[must_use]
    pub fn lines(&self) -> &[(Sku, Quantity)] {
        &self.lines
    }

    /// Current status.
    #[must_use]
    pub fn status(&self) -> Status {
        self.status
    }

    /// Placed → Shipped.
    ///
    /// # Errors
    /// [`DomainError::InvalidTransition`] from any other status.
    pub fn ship(&mut self) -> Result<(), DomainError> {
        self.transition("ship", Status::Shipped)
    }

    /// Placed → Cancelled.
    ///
    /// # Errors
    /// [`DomainError::InvalidTransition`] from any other status.
    pub fn cancel(&mut self) -> Result<(), DomainError> {
        self.transition("cancel", Status::Cancelled)
    }

    fn transition(&mut self, action: &'static str, to: Status) -> Result<(), DomainError> {
        if self.status != Status::Placed {
            return Err(DomainError::InvalidTransition {
                action,
                from: self.status,
            });
        }
        self.status = to;
        Ok(())
    }
}
// ANCHOR_END: domain

#[cfg(test)]
mod tests {
    use super::*;

    fn line(s: &str, n: u16) -> (Sku, Quantity) {
        (
            Sku::parse(s).expect("valid sku"),
            Quantity::new(n).expect("valid qty"),
        )
    }

    #[test]
    fn validation_and_merging() {
        assert!(Sku::parse("ab").is_err());
        assert!(Sku::parse("BOOK-1").is_ok());
        assert!(Quantity::new(0).is_err());
        assert_eq!(
            Order::place(OrderId(1), vec![]),
            Err(DomainError::EmptyOrder)
        );
        let o = Order::place(
            OrderId(1),
            vec![line("PEN", 2), line("PEN", 3), line("INK", 1)],
        )
        .expect("valid");
        assert_eq!(o.lines().len(), 2);
        assert_eq!(o.lines()[0].1.get(), 5);
        let too_many = Order::place(OrderId(2), vec![line("PEN", 600), line("PEN", 600)]);
        assert_eq!(too_many, Err(DomainError::InvalidQuantity(1200)));
    }

    #[test]
    fn lifecycle_transitions() {
        let mut o = Order::place(OrderId(1), vec![line("PEN", 1)]).expect("valid");
        o.ship().expect("placed → shipped");
        assert_eq!(
            o.cancel(),
            Err(DomainError::InvalidTransition {
                action: "cancel",
                from: Status::Shipped
            })
        );
    }
}
