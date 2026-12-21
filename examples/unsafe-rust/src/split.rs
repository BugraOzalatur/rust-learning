//! Re-implementing `slice::split_at_mut`: the canonical "the borrow checker
//! can't prove it, but it's true" case.

// ANCHOR: split_at_mut
/// Splits a mutable slice into two non-overlapping mutable halves.
///
/// Safe Rust can't express this: two `&mut` borrows derived from the same
/// `&mut [T]` look like aliasing to the borrow checker, even though the
/// ranges `[0, mid)` and `[mid, len)` are disjoint.
///
/// # Panics
/// If `mid > slice.len()`. The check comes *before* any unsafe code, so the
/// unsafe block can rely on it.
pub fn split_at_mut<T>(slice: &mut [T], mid: usize) -> (&mut [T], &mut [T]) {
    let len = slice.len();
    assert!(mid <= len, "mid {mid} out of bounds for length {len}");
    let ptr = slice.as_mut_ptr();
    // SAFETY:
    // - `ptr` is valid for reads and writes of `len` elements, because it comes from a
    //   live `&mut [T]` of length `len`, and it is properly aligned and non-null.
    // - `mid <= len` (asserted above), so `ptr.add(mid)` stays within the allocation
    //   (one-past-the-end is allowed), and `len - mid` does not underflow.
    // - The two ranges `[0, mid)` and `[mid, len)` are disjoint, so the two `&mut`
    //   slices never alias.
    // - Both results borrow from `slice` for the same lifetime, so neither can outlive it.
    unsafe {
        (
            std::slice::from_raw_parts_mut(ptr, mid),
            std::slice::from_raw_parts_mut(ptr.add(mid), len - mid),
        )
    }
}
// ANCHOR_END: split_at_mut

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn halves_are_independent() {
        let mut v = [1, 2, 3, 4, 5];
        let (a, b) = split_at_mut(&mut v, 2);
        a[0] = 10;
        b[0] = 30;
        a.swap(0, 1);
        assert_eq!(v, [2, 10, 30, 4, 5]);
    }

    #[test]
    fn edges() {
        let mut v = [1, 2, 3];
        let (a, b) = split_at_mut(&mut v, 0);
        assert!(a.is_empty());
        assert_eq!(b.len(), 3);
        let (a, b) = split_at_mut(&mut v, 3);
        assert_eq!((a.len(), b.len()), (3, 0));
        let mut empty: [u8; 0] = [];
        let (a, b) = split_at_mut(&mut empty, 0);
        assert!(a.is_empty() && b.is_empty());
    }

    #[test]
    #[should_panic(expected = "out of bounds")]
    fn out_of_bounds_panics_before_unsafe() {
        let mut v = [1, 2, 3];
        let _ = split_at_mut(&mut v, 4);
    }

    #[test]
    fn zero_sized_types() {
        let mut v = [(), (), ()];
        let (a, b) = split_at_mut(&mut v, 1);
        assert_eq!((a.len(), b.len()), (1, 2));
    }
}
