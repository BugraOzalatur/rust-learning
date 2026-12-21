//! Application layer: use cases. Orchestrates domain objects through ports.

use crate::domain::{DomainError, Order, OrderId, Quantity, Sku};

// ANCHOR: port
/// Port: what the application needs from storage. There are two real
/// implementations (in memory, append-only file), so the trait is justified.
pub trait OrderRepository {
    /// Allocates the next id.
    ///
    /// # Errors
    /// Storage failure.
    fn next_id(&mut self) -> Result<OrderId, StorageError>;
    /// Inserts or replaces an order.
    ///
    /// # Errors
    /// Storage failure.
    fn save(&mut self, order: &Order) -> Result<(), StorageError>;
    /// Loads an order.
    ///
    /// # Errors
    /// Storage failure (not "not found": that is `Ok(None)`).
    fn get(&self, id: OrderId) -> Result<Option<Order>, StorageError>;
}

/// Adapter-level failure, opaque to the application except for its message.
#[derive(Debug, thiserror::Error)]
#[error("storage error: {0}")]
pub struct StorageError(#[from] pub Box<dyn std::error::Error + Send + Sync>);
// ANCHOR_END: port

// ANCHOR: service
/// Use-case errors: what a caller (CLI, HTTP handler) needs to distinguish.
#[derive(Debug, thiserror::Error)]
pub enum AppError {
    /// Bad input or rule violation → a 4xx response or exit code 2 at the edge.
    #[error(transparent)]
    Domain(#[from] DomainError),
    /// No such order → 404.
    #[error("order {0:?} not found")]
    NotFound(OrderId),
    /// Infrastructure failure → 5xx; details are logged, not shown.
    #[error(transparent)]
    Storage(#[from] StorageError),
}

/// Raw input as an adapter received it (strings and numbers, unvalidated).
#[derive(Debug, Clone)]
pub struct PlaceOrderInput {
    /// `(sku, quantity)` pairs.
    pub lines: Vec<(String, u16)>,
}

/// The application service: generic over the repository (static dispatch; a
/// `Box<dyn OrderRepository>` would also work).
#[derive(Debug)]
pub struct OrderService<R> {
    repo: R,
}

impl<R: OrderRepository> OrderService<R> {
    /// Wires the service to a repository adapter.
    pub fn new(repo: R) -> Self {
        Self { repo }
    }

    /// Use case: parse input → domain rules → persist.
    ///
    /// # Errors
    /// [`AppError::Domain`] for invalid input, [`AppError::Storage`] for infrastructure failures.
    pub fn place_order(&mut self, input: &PlaceOrderInput) -> Result<OrderId, AppError> {
        let lines = input
            .lines
            .iter()
            .map(|(s, n)| Ok((Sku::parse(s)?, Quantity::new(*n)?)))
            .collect::<Result<Vec<_>, DomainError>>()?;
        let order = Order::place(self.repo.next_id()?, lines)?;
        self.repo.save(&order)?;
        Ok(order.id)
    }

    /// Use case: ship.
    ///
    /// # Errors
    /// Not found, invalid transition or storage failure.
    pub fn ship(&mut self, id: OrderId) -> Result<(), AppError> {
        let mut order = self.repo.get(id)?.ok_or(AppError::NotFound(id))?;
        order.ship()?;
        self.repo.save(&order)?;
        Ok(())
    }

    /// Query.
    ///
    /// # Errors
    /// Not found or storage failure.
    pub fn get(&self, id: OrderId) -> Result<Order, AppError> {
        self.repo.get(id)?.ok_or(AppError::NotFound(id))
    }

    /// Gives the adapter back (for example to inspect it in tests).
    pub fn into_repo(self) -> R {
        self.repo
    }
}
// ANCHOR_END: service
