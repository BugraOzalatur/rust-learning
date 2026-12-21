//! `MaybeUninit` and panic safety: initializing an array element by element.

use std::mem::{self, MaybeUninit};

// ANCHOR: array_from_fn
/// Builds `[T; N]` by calling `f(0), f(1), ...`. This is what `std::array::from_fn`
/// does; prefer the std version in real code.
///
/// The hard part is **panic safety**. If `f` panics at index `k`, elements
/// `0..k` are initialized and must be dropped, and elements `k..N` are
/// garbage and must **not** be dropped. A drop guard tracks exactly that.
pub fn array_from_fn<T, const N: usize>(mut f: impl FnMut(usize) -> T) -> [T; N] {
    struct Guard<'a, T> {
        slots: &'a mut [MaybeUninit<T>],
        initialized: usize,
    }

    impl<T> Drop for Guard<'_, T> {
        fn drop(&mut self) {
            // Runs only if `f` panicked (on success the guard is forgotten).
            for slot in &mut self.slots[..self.initialized] {
                // SAFETY: exactly the first `initialized` slots were written, and none of them
                // has been dropped or moved out yet.
                unsafe { slot.assume_init_drop() };
            }
        }
    }

    // An array of `MaybeUninit` needs no initialization; that is the point of the type.
    let mut slots: [MaybeUninit<T>; N] = [const { MaybeUninit::uninit() }; N];
    let mut guard = Guard {
        slots: &mut slots,
        initialized: 0,
    };
    for i in 0..N {
        guard.slots[i].write(f(i)); // if f panics here, `guard` drops elements 0..i
        guard.initialized += 1;
    }
    mem::forget(guard); // success: ownership of all N elements passes to the result

    slots.map(|slot| {
        // SAFETY: the loop above initialized all N slots, and the guard was forgotten, so each
        // value is moved out exactly once here.
        unsafe { slot.assume_init() }
    })
}
// ANCHOR_END: array_from_fn

#[cfg(test)]
mod tests {
    use super::*;
    use std::panic::{AssertUnwindSafe, catch_unwind};
    use std::rc::Rc;

    #[test]
    fn builds_arrays() {
        let squares: [u64; 5] = array_from_fn(|i| (i * i) as u64);
        assert_eq!(squares, [0, 1, 4, 9, 16]);
        let strings: [String; 3] = array_from_fn(|i| i.to_string());
        assert_eq!(strings, ["0", "1", "2"]);
        let empty: [String; 0] = array_from_fn(|_| unreachable!());
        assert!(empty.is_empty());
    }

    #[test]
    fn panic_drops_only_initialized_elements() {
        let tracker = Rc::new(());
        let result = catch_unwind(AssertUnwindSafe(|| {
            let _: [Rc<()>; 6] = array_from_fn(|i| {
                assert!(i != 3, "fail at 3");
                Rc::clone(&tracker)
            });
        }));
        assert!(result.is_err());
        // 3 clones were created and all 3 dropped by the guard: no leak, no double drop.
        assert_eq!(Rc::strong_count(&tracker), 1);
    }
}
