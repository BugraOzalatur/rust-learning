//! WebAssembly template.
//!
//! - [`core`]: plain Rust, no wasm types, fully testable with `cargo test` on the host.
//! - this module: the thin `#[wasm_bindgen]` boundary that converts types and errors.
//!
//! Imported JS functions (including `JsError::new`) can only run inside a wasm host, so
//! the boundary is kept trivial and the logic lives in `core`.

pub mod core;

use wasm_bindgen::prelude::*;

/// Greedy word wrap, exported to JavaScript as `wrapText(text, width)`.
///
/// # Errors
/// A JavaScript `Error` when `width` is 0 or larger than 1000.
#[wasm_bindgen(js_name = wrapText)]
pub fn wrap_text(text: &str, width: usize) -> Result<String, JsError> {
    core::wrap(text, width).map_err(|e| JsError::new(&e.to_string()))
}

/// Word, line and character counts, exported as a small JS object with getters.
#[wasm_bindgen]
#[derive(Debug, Clone, Copy)]
pub struct Stats {
    inner: core::Stats,
}

#[wasm_bindgen]
impl Stats {
    /// Computes statistics for `text`.
    #[wasm_bindgen(constructor)]
    #[must_use]
    pub fn new(text: &str) -> Self {
        Self {
            inner: core::stats(text),
        }
    }
    /// Number of words.
    #[wasm_bindgen(getter)]
    #[must_use]
    pub fn words(&self) -> usize {
        self.inner.words
    }
    /// Number of lines.
    #[wasm_bindgen(getter)]
    #[must_use]
    pub fn lines(&self) -> usize {
        self.inner.lines
    }
    /// Number of Unicode scalar values.
    #[wasm_bindgen(getter)]
    #[must_use]
    pub fn chars(&self) -> usize {
        self.inner.chars
    }
}
