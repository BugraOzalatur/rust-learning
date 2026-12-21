//! A minimal growable vector: manual allocation, uninitialized capacity and drop.
//!
//! Teaching code. `std::vec::Vec` does all of this, plus much more, and is
//! audited. Don't use `MiniVec` in real programs.

use std::alloc::{self, Layout};
use std::marker::PhantomData;
use std::mem::size_of;
use std::ops::{Deref, DerefMut};
use std::ptr::{self, NonNull};

// ANCHOR: struct
/// A growable array.
///
/// # Invariants (what every `unsafe` block below relies on)
/// - **I1** If `T` is zero-sized: `cap == usize::MAX`, `ptr` is dangling and nothing is allocated.
/// - **I2** Otherwise, if `cap == 0`: `ptr` is dangling and nothing is allocated.
/// - **I3** Otherwise, `ptr` points to a live allocation from the global allocator with layout
///   `Layout::array::<T>(cap)`.
/// - **I4** `len <= cap`, and the elements `[0, len)` are initialized; `[len, cap)` are not.
pub struct MiniVec<T> {
    ptr: NonNull<T>,
    cap: usize,
    len: usize,
    /// Tells the drop checker that we own `T` values (and will drop them).
    _owns: PhantomData<T>,
}

// SAFETY: `MiniVec<T>` owns its elements uniquely, exactly like `Vec<T>`. Sending it sends the
// `T`s, which is fine when `T: Send`. Sharing `&MiniVec<T>` only gives out `&T`, which is fine
// when `T: Sync`. Without these impls the raw `NonNull` would make the type `!Send + !Sync`.
unsafe impl<T: Send> Send for MiniVec<T> {}
// SAFETY: see the `Send` impl above.
unsafe impl<T: Sync> Sync for MiniVec<T> {}
// ANCHOR_END: struct

impl<T> MiniVec<T> {
    /// Creates an empty vector without allocating.
    #[must_use]
    pub const fn new() -> Self {
        let cap = if size_of::<T>() == 0 { usize::MAX } else { 0 }; // I1 / I2
        Self {
            ptr: NonNull::dangling(),
            cap,
            len: 0,
            _owns: PhantomData,
        }
    }

    /// Number of elements.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.len
    }

    /// `true` if there are no elements.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Allocated capacity (`usize::MAX` for zero-sized types).
    #[must_use]
    pub const fn capacity(&self) -> usize {
        self.cap
    }

    // ANCHOR: grow
    fn grow(&mut self) {
        // For ZSTs cap == usize::MAX, so reaching here means len == usize::MAX.
        assert!(size_of::<T>() != 0, "capacity overflow");
        let new_cap = if self.cap == 0 {
            4
        } else {
            self.cap.checked_mul(2).expect("capacity overflow")
        };
        // `Layout::array` fails if the size would exceed isize::MAX, a requirement of the allocator APIs.
        let new_layout = Layout::array::<T>(new_cap).expect("capacity overflow");

        let raw = if self.cap == 0 {
            // SAFETY: `new_layout` has non-zero size: `T` is not zero-sized (asserted) and
            // `new_cap > 0`. `alloc` requires a non-zero-size layout; nothing else.
            unsafe { alloc::alloc(new_layout) }
        } else {
            let old_layout = Layout::array::<T>(self.cap).expect("valid: it was allocated (I3)");
            // SAFETY: by I3, `self.ptr` was allocated by the global allocator with `old_layout`.
            // `new_layout.size()` is non-zero and (checked by `Layout::array`) does not overflow
            // isize when rounded up to the alignment. On failure `realloc` returns null and the
            // old block stays valid; we then abort through `handle_alloc_error`.
            unsafe {
                alloc::realloc(
                    self.ptr.as_ptr().cast::<u8>(),
                    old_layout,
                    new_layout.size(),
                )
            }
        };
        self.ptr = match NonNull::new(raw.cast::<T>()) {
            Some(p) => p,
            None => alloc::handle_alloc_error(new_layout),
        };
        self.cap = new_cap; // I3 holds again
    }
    // ANCHOR_END: grow

    // ANCHOR: push_pop
    /// Appends an element, growing if needed (amortized O(1)).
    pub fn push(&mut self, value: T) {
        if self.len == self.cap {
            self.grow();
        }
        // SAFETY: now `len < cap`, so `ptr.add(len)` is in bounds of the allocation (I3); for
        // ZSTs any non-null aligned pointer is valid for zero-sized writes (I1). The slot is
        // uninitialized (I4), so `write` overwrites without dropping garbage.
        unsafe { self.ptr.as_ptr().add(self.len).write(value) };
        self.len += 1; // I4: slot `len - 1` is now initialized
    }

    /// Removes and returns the last element.
    pub fn pop(&mut self) -> Option<T> {
        if self.len == 0 {
            return None;
        }
        self.len -= 1; // I4: slot `len` is now logically uninitialized...
        // SAFETY: ...but it *was* initialized (I4 before the decrement), and decrementing `len`
        // first means it will never be read or dropped again. Ownership moves out exactly once.
        Some(unsafe { self.ptr.as_ptr().add(self.len).read() })
    }
    // ANCHOR_END: push_pop
}

impl<T> Default for MiniVec<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T> Deref for MiniVec<T> {
    type Target = [T];
    fn deref(&self) -> &[T] {
        // SAFETY: `ptr` is non-null and aligned (dangling pointers are aligned too), the first
        // `len` elements are initialized (I4), and the shared borrow of `self` keeps them alive
        // and unmodified for the slice's lifetime. `len == 0` with a dangling pointer is allowed.
        unsafe { std::slice::from_raw_parts(self.ptr.as_ptr(), self.len) }
    }
}

impl<T> DerefMut for MiniVec<T> {
    fn deref_mut(&mut self) -> &mut [T] {
        // SAFETY: as in `deref`, plus `&mut self` guarantees exclusive access.
        unsafe { std::slice::from_raw_parts_mut(self.ptr.as_ptr(), self.len) }
    }
}

// ANCHOR: drop
impl<T> Drop for MiniVec<T> {
    fn drop(&mut self) {
        // SAFETY: elements `[0, len)` are initialized (I4) and are dropped exactly once here.
        // If one element's destructor panics, the slice drop glue still drops the rest; the
        // buffer then leaks, which is safe.
        unsafe { ptr::drop_in_place(ptr::slice_from_raw_parts_mut(self.ptr.as_ptr(), self.len)) };
        if size_of::<T>() != 0 && self.cap != 0 {
            let layout = Layout::array::<T>(self.cap).expect("valid: it was allocated (I3)");
            // SAFETY: by I3 the block was allocated with exactly this layout and not freed yet.
            unsafe { alloc::dealloc(self.ptr.as_ptr().cast::<u8>(), layout) };
        }
    }
}
// ANCHOR_END: drop

#[cfg(test)]
mod tests {
    use super::*;
    use std::rc::Rc;

    #[test]
    fn push_pop_and_growth() {
        let mut v = MiniVec::new();
        assert_eq!(v.capacity(), 0);
        for i in 0..100 {
            v.push(i);
        }
        assert_eq!(v.len(), 100);
        assert!(v.capacity() >= 100);
        assert_eq!(v[42], 42);
        assert_eq!(v.iter().sum::<i32>(), 4950);
        assert_eq!(v.pop(), Some(99));
        v[0] = -1;
        assert_eq!(v.first(), Some(&-1));
    }

    #[test]
    fn heap_owning_elements_are_dropped_exactly_once() {
        let tracker = Rc::new(());
        {
            let mut v = MiniVec::new();
            for _ in 0..10 {
                v.push(Rc::clone(&tracker));
            }
            assert_eq!(Rc::strong_count(&tracker), 11);
            drop(v.pop()); // popped element dropped by the caller
            assert_eq!(Rc::strong_count(&tracker), 10);
        } // remaining 9 dropped by MiniVec::drop
        assert_eq!(Rc::strong_count(&tracker), 1);
    }

    #[test]
    fn strings_survive_reallocation() {
        let mut v = MiniVec::new();
        for i in 0..50 {
            v.push(format!("item-{i}"));
        }
        assert_eq!(v[49], "item-49");
        assert_eq!(v[0], "item-0");
    }

    #[test]
    fn zero_sized_types_never_allocate() {
        let mut v = MiniVec::new();
        for _ in 0..1000 {
            v.push(());
        }
        assert_eq!(v.len(), 1000);
        assert_eq!(v.capacity(), usize::MAX);
        assert_eq!(v.pop(), Some(()));
    }

    #[test]
    fn empty_vec_drop_and_deref() {
        let v: MiniVec<String> = MiniVec::default();
        assert!(v.is_empty());
        assert_eq!(&*v, &[] as &[String]);
    }

    #[test]
    fn is_send_and_sync_when_t_is() {
        fn check<T: Send + Sync>() {}
        check::<MiniVec<String>>();
    }
}
