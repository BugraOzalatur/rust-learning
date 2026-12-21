//! Memory-layout experiment for `docs/04-memory-management`.
//!
//! Run the report with `cargo run -p memory-layout`.
//!
//! Tests here assert only **documented guarantees**, for example
//! `repr(C)` field order, `Option<&T>` having the size of `&T`, and
//! `repr(transparent)`. Anything that depends on the compiler's `repr(Rust)`
//! choices is *printed*, never asserted, because it can change between
//! compiler versions (Reference: "Type layout").

use std::mem::{align_of, offset_of, size_of};
use std::num::NonZeroU32;

/// A row of the layout report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayoutRow {
    /// Type name as written.
    pub name: &'static str,
    /// `size_of` in bytes.
    pub size: usize,
    /// `align_of` in bytes.
    pub align: usize,
    /// Whether the *size* is guaranteed by the language on every target
    /// (`usize`-relative sizes count as guaranteed). Alignment of primitives
    /// such as `u64` is target-dependent (4 on some 32-bit targets).
    pub size_guaranteed: bool,
}

macro_rules! row {
    ($t:ty, $guaranteed:expr) => {
        LayoutRow {
            name: stringify!($t),
            size: size_of::<$t>(),
            align: align_of::<$t>(),
            size_guaranteed: $guaranteed,
        }
    };
}

// ANCHOR: padding_types
/// Field order as declared. `repr(C)` keeps it, so padding is predictable:
/// 1 (a) + 3 (pad) + 4 (b) + 1 (c) + 3 (tail pad) = 12 bytes.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct PaddedC {
    /// 1 byte
    pub a: u8,
    /// 4 bytes, align 4
    pub b: u32,
    /// 1 byte
    pub c: u8,
}

/// Same fields with the default `repr(Rust)`: the compiler *may* reorder them.
/// Current rustc usually produces 8 bytes, but that is not guaranteed.
#[derive(Debug, Clone, Copy)]
pub struct PaddedRust {
    /// 1 byte
    pub a: u8,
    /// 4 bytes, align 4
    pub b: u32,
    /// 1 byte
    pub c: u8,
}

/// Same fields in `repr(C)`, manually ordered from largest to smallest alignment.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct ReorderedC {
    /// 4 bytes
    pub b: u32,
    /// 1 byte
    pub a: u8,
    /// 1 byte
    pub c: u8,
}
// ANCHOR_END: padding_types

/// `repr(transparent)`: guaranteed identical layout and ABI to the single non-ZST field.
#[repr(transparent)]
#[derive(Debug, Clone, Copy)]
pub struct UserId(pub u64);

/// A data-carrying enum; its tag and payload layout is an implementation detail.
#[derive(Debug)]
pub enum Message {
    /// No payload
    Quit,
    /// 2 × i32
    Move {
        /// x
        x: i32,
        /// y
        y: i32,
    },
    /// Heap string
    Write(String),
}

/// Builds the report shown by `main`.
#[must_use]
pub fn report() -> Vec<LayoutRow> {
    vec![
        row!(u8, true),
        row!(u64, true),
        row!(u128, true), // size is 16; alignment is target-dependent
        row!(usize, true),
        row!(char, true),
        row!(bool, true),
        row!((), true),
        row!(&u8, true),
        row!(&[u8], false), // wide pointer: currently 2 words, documented as "do not rely on"
        row!(&str, false),
        row!(&dyn std::fmt::Debug, false), // fat pointer: (ptr, vtable)
        row!(Box<u64>, true),
        row!(Option<Box<u64>>, true), // null-pointer optimization is guaranteed
        row!(Option<&u8>, true),
        row!(Option<NonZeroU32>, true),
        row!(Option<u32>, false),
        row!(String, false),
        row!(Vec<u8>, false),
        row!(Option<String>, false), // niche in the capacity/pointer; current rustc: same size as String
        row!(PaddedC, true),
        row!(PaddedRust, false),
        row!(ReorderedC, true),
        row!(UserId, true),
        row!(Message, false),
        row!(std::rc::Rc<u8>, false),
        row!(std::sync::Arc<u8>, false),
        row!(std::cell::RefCell<u8>, false),
        row!(std::sync::Mutex<u8>, false),
    ]
}

/// Field offsets of [`PaddedC`] (guaranteed by `repr(C)`).
#[must_use]
pub fn padded_c_offsets() -> [usize; 3] {
    [
        offset_of!(PaddedC, a),
        offset_of!(PaddedC, b),
        offset_of!(PaddedC, c),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repr_c_layout_is_guaranteed() {
        assert_eq!(size_of::<PaddedC>(), 12);
        assert_eq!(align_of::<PaddedC>(), 4);
        assert_eq!(padded_c_offsets(), [0, 4, 8]);
        assert_eq!(size_of::<ReorderedC>(), 8);
    }

    #[test]
    fn repr_rust_only_has_a_lower_bound() {
        // Fields never overlap, so the size is at least the sum of the field sizes.
        // Anything tighter (e.g. "8 bytes") is a current-rustc observation, not a rule.
        let sum = size_of::<u8>() * 2 + size_of::<u32>();
        assert!(size_of::<PaddedRust>() >= sum);
    }

    #[test]
    fn guaranteed_niche_optimizations() {
        // Documented in std::option ("Representation").
        assert_eq!(size_of::<Option<&u8>>(), size_of::<&u8>());
        assert_eq!(size_of::<Option<Box<u64>>>(), size_of::<Box<u64>>());
        assert_eq!(size_of::<Option<NonZeroU32>>(), size_of::<u32>());
        assert_eq!(
            size_of::<Option<std::ptr::NonNull<u8>>>(),
            size_of::<*mut u8>()
        );
    }

    #[test]
    fn primitive_guarantees() {
        assert_eq!(size_of::<char>(), 4);
        assert_eq!(size_of::<bool>(), 1);
        assert_eq!(size_of::<()>(), 0);
        assert_eq!(size_of::<UserId>(), size_of::<u64>());
        assert_eq!(align_of::<UserId>(), align_of::<u64>());
        // Pointers to DSTs are guaranteed to be *at least* pointer-sized. "Two words" is
        // current behaviour the Reference explicitly says not to rely on.
        assert!(size_of::<&[u8]>() >= size_of::<&u8>());
        assert!(size_of::<&str>() >= size_of::<&u8>());
    }

    #[test]
    fn report_is_complete_and_consistent() {
        for row in report() {
            assert!(row.align.is_power_of_two(), "{}", row.name);
            assert_eq!(
                row.size % row.align,
                0,
                "size is a multiple of align: {}",
                row.name
            );
        }
    }
}
