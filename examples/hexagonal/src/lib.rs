//! A small hexagonal ("ports and adapters") application.
//!
//! ```text
//!            adapters (I/O)                      core (pure)
//!  ┌──────────────────────────┐      ┌───────────────────────────────┐
//!  │ InMemoryRepo / FileRepo  │─impl─▶ port: OrderRepository (trait) │
//!  └──────────────────────────┘      │                               │
//!  ┌──────────────────────────┐ calls│ application: OrderService     │
//!  │ CLI / HTTP / tests       │─────▶│ domain: Order, Sku, Quantity  │
//!  └──────────────────────────┘      └───────────────────────────────┘
//! ```
//!
//! Dependency rule: `domain` depends on nothing; `application` depends on
//! `domain` and the port; `adapters` depend inward. The core never imports an
//! adapter, which the module structure (and, in a larger project, separate
//! crates) enforces.

pub mod adapters;
pub mod application;
pub mod domain;
