//! `my-lib`: replace this with what the library does and why.
//!
//! # Example
//!
//! ```
//! use my_lib::{Slug, SlugError};
//!
//! let s = Slug::parse("Hello, World!")?;
//! assert_eq!(s.as_str(), "hello-world");
//! # Ok::<(), SlugError>(())
//! ```
//!
//! # Features
//!
//! - `serde`: `Serialize`/`Deserialize` for [`Slug`].

mod slug;

pub use slug::{Slug, SlugError};
