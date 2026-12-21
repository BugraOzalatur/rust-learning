//! Creational patterns, as they actually appear in idiomatic Rust.
//!
//! | Pattern | Module | Rust idiom |
//! |---|---|---|
//! | Constructor | [`constructor`] | `new` / `try_new` / `Default` / `From` |
//! | Builder | [`builder`] | consuming builder whose `build()` returns `Result` |
//! | Factory | [`factory`] | function or enum match returning `Box<dyn Trait>` / an enum |
//! | Singleton alternatives | [`singleton`] | `std::sync::LazyLock` / `OnceLock`, or pass dependencies explicitly |

pub mod builder;
pub mod constructor;
pub mod factory;
pub mod singleton;
