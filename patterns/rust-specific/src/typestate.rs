//! # Type-state
//!
//! **Problem.** An object goes through states (`Draft → Submitted →
//! Approved`) and some operations are valid only in some states. Runtime
//! checks (`if self.state != Draft { return Err(..) }`) can be forgotten and
//! are tested only at runtime.
//!
//! **Solution.** Each state is a type parameter. Transitions consume `self`
//! and return the next state, so a stale handle cannot be reused, and
//! methods exist only on the states where they make sense.
//!
//! ```
//! use patterns_rust_specific::typestate::Order;
//! let order = Order::new("ORD-1")
//!     .add_item("book", 2)
//!     .submit()               // Draft -> Submitted
//!     .expect("non-empty order")
//!     .approve("alice");      // Submitted -> Approved
//! assert_eq!(order.approved_by(), "alice");
//! ```
//!
//! Calling an operation in the wrong state is a compile error:
//!
//! ```compile_fail,E0599
//! use patterns_rust_specific::typestate::Order;
//! let order = Order::new("ORD-1").add_item("book", 1);
//! order.approve("alice"); // error[E0599]: no method named `approve` found for `Order<Draft>`
//! ```
//!
//! **Benefits.** Illegal transitions are impossible, with zero runtime cost
//! because the state markers are zero-sized.
//!
//! **Drawbacks.** Every state is a different type, so a `Vec` of orders in
//! mixed states needs an enum wrapper. States read from a database must be
//! turned back into types with a runtime `match`. Error messages are harder
//! for newcomers.
//!
//! **When to avoid.** When the state is data that changes at runtime from
//! external input, for example a workflow engine with user-defined states.
//! Use an `enum` and a `match` there.

use std::marker::PhantomData;

/// State: being edited.
#[derive(Debug)]
pub enum Draft {}
/// State: waiting for approval.
#[derive(Debug)]
pub enum Submitted {}
/// State: approved; the approver is stored in [`Order::approved_by`].
#[derive(Debug)]
pub enum Approved {}

/// An order whose state is tracked at compile time.
#[derive(Debug)]
pub struct Order<S> {
    id: String,
    items: Vec<(String, u32)>,
    approver: Option<String>,
    _state: PhantomData<S>,
}

/// `submit` on an empty order.
#[derive(Debug, PartialEq, Eq)]
pub struct EmptyOrder;

impl<S> Order<S> {
    /// Available in every state.
    #[must_use]
    pub fn id(&self) -> &str {
        &self.id
    }
    /// Available in every state.
    #[must_use]
    pub fn items(&self) -> &[(String, u32)] {
        &self.items
    }

    fn transition<T>(self) -> Order<T> {
        Order {
            id: self.id,
            items: self.items,
            approver: self.approver,
            _state: PhantomData,
        }
    }
}

impl Order<Draft> {
    /// New draft.
    pub fn new(id: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            items: Vec::new(),
            approver: None,
            _state: PhantomData,
        }
    }

    /// Only drafts can be edited.
    #[must_use]
    pub fn add_item(mut self, sku: impl Into<String>, qty: u32) -> Self {
        self.items.push((sku.into(), qty));
        self
    }

    /// Draft → Submitted. Business rules that need runtime data still return `Result`.
    ///
    /// # Errors
    /// [`EmptyOrder`] if no items were added.
    pub fn submit(self) -> Result<Order<Submitted>, EmptyOrder> {
        if self.items.is_empty() {
            Err(EmptyOrder)
        } else {
            Ok(self.transition())
        }
    }
}

impl Order<Submitted> {
    /// Submitted → Approved.
    #[must_use]
    pub fn approve(mut self, approver: impl Into<String>) -> Order<Approved> {
        self.approver = Some(approver.into());
        self.transition()
    }

    /// Submitted → Draft (sent back for changes).
    #[must_use]
    pub fn reject(self) -> Order<Draft> {
        self.transition()
    }
}

impl Order<Approved> {
    /// Only approved orders have an approver; the accessor exists only here.
    #[must_use]
    pub fn approved_by(&self) -> &str {
        // Invariant: `approve` is the only way into `Approved`, and it always sets `approver`.
        self.approver.as_deref().unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_lifecycle_with_rejection() {
        let submitted = Order::new("A").add_item("pen", 3).submit().unwrap();
        let draft_again = submitted.reject().add_item("ink", 1);
        let approved = draft_again.submit().unwrap().approve("bob");
        assert_eq!(approved.id(), "A");
        assert_eq!(approved.items().len(), 2);
        assert_eq!(approved.approved_by(), "bob");
    }

    #[test]
    fn empty_orders_cannot_be_submitted() {
        assert_eq!(Order::new("B").submit().unwrap_err(), EmptyOrder);
    }

    #[test]
    fn state_markers_are_zero_sized() {
        assert_eq!(
            std::mem::size_of::<Order<Draft>>(),
            std::mem::size_of::<Order<Approved>>()
        );
        assert_eq!(std::mem::size_of::<PhantomData<Draft>>(), 0);
    }
}
