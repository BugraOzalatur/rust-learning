//! Generic associated types (GATs, stable since Rust 1.65): a *lending* iterator
//! whose items borrow from the iterator itself, which `Iterator` can't express.

// ANCHOR: lending
/// Like `Iterator`, but each item may borrow from `self`, so only one item
/// can be alive at a time.
pub trait LendingIterator {
    /// The item type, generic over the lifetime of the `&mut self` borrow.
    type Item<'a>
    where
        Self: 'a;

    /// Advances and returns the next item, which borrows `self` mutably.
    fn next(&mut self) -> Option<Self::Item<'_>>;
}

/// Overlapping *mutable* windows: `[a, b, c, d]` → `[a, b]`, `[b, c]`, `[c, d]`.
/// `slice::windows` only gives `&[T]`. A `windows_mut` with `Iterator` is
/// impossible, because two consecutive windows overlap and could be held together.
#[derive(Debug)]
pub struct WindowsMut<'s, T> {
    slice: &'s mut [T],
    size: usize,
    pos: usize,
}

impl<'s, T> WindowsMut<'s, T> {
    /// # Panics
    /// If `size == 0`.
    pub fn new(slice: &'s mut [T], size: usize) -> Self {
        assert!(size > 0, "window size must be non-zero");
        Self {
            slice,
            size,
            pos: 0,
        }
    }
}

impl<T> LendingIterator for WindowsMut<'_, T> {
    type Item<'a>
        = &'a mut [T]
    where
        Self: 'a;

    fn next(&mut self) -> Option<&mut [T]> {
        let window = self.slice.get_mut(self.pos..self.pos + self.size)?;
        self.pos += 1;
        Some(window)
    }
}
// ANCHOR_END: lending

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefix_sums_with_overlapping_mutable_windows() {
        let mut v = [1, 2, 3, 4, 5];
        let mut w = WindowsMut::new(&mut v, 2);
        while let Some(win) = w.next() {
            win[1] += win[0]; // each window sees the previous window's write
        }
        assert_eq!(v, [1, 3, 6, 10, 15]);
    }

    #[test]
    fn window_larger_than_slice_yields_nothing() {
        let mut v = [1, 2];
        let mut w = WindowsMut::new(&mut v, 3);
        assert!(w.next().is_none());
    }
}
