//! In-memory repository: for tests, demos and single-process tools.

use crate::application::{OrderRepository, StorageError};
use crate::domain::{Order, OrderId};
use std::collections::BTreeMap;

/// Orders in a `BTreeMap`.
#[derive(Debug, Default)]
pub struct InMemoryRepo {
    next: u64,
    orders: BTreeMap<OrderId, Order>,
}

impl OrderRepository for InMemoryRepo {
    fn next_id(&mut self) -> Result<OrderId, StorageError> {
        self.next += 1;
        Ok(OrderId(self.next))
    }

    fn save(&mut self, order: &Order) -> Result<(), StorageError> {
        self.orders.insert(order.id, order.clone());
        Ok(())
    }

    fn get(&self, id: OrderId) -> Result<Option<Order>, StorageError> {
        Ok(self.orders.get(&id).cloned())
    }
}
