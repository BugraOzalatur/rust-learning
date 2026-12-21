//! Structural patterns, as they appear in idiomatic Rust.
//!
//! | Pattern | Module | Rust idiom |
//! |---|---|---|
//! | Adapter | [`adapter`] | Implement *your* trait for a foreign type (or a newtype around it) |
//! | Facade | [`facade`] | A small struct with a few high-level methods over subsystems |
//! | Decorator | [`decorator`] | A generic wrapper `Logged<T: Trait>` that implements `Trait` itself |
//! | Composite | [`composite`] | A recursive `enum` (tree) with `Box`/`Vec` children |
//! | Proxy | [`proxy`] | A wrapper that adds caching / lazy loading / access control |

pub mod adapter;
pub mod composite;
pub mod decorator;
pub mod facade;
pub mod proxy;
