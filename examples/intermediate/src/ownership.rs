//! Ownership, moves, copies, borrows and reborrows.
//!
//! # Use after move (E0382)
//!
//! A `String` owns a heap buffer. Assigning it *moves* ownership, and the old
//! binding becomes unusable, so the buffer cannot be freed twice.
//!
//! ```compile_fail,E0382
//! let a = String::from("hi");
//! let b = a;            // ownership moves to `b`
//! println!("{a}");      // error[E0382]: borrow of moved value: `a`
//! # drop(b);
//! ```
//!
//! Fix: borrow if you only need to read, or clone if you really need two owners.
//!
//! ```
//! let a = String::from("hi");
//! let b = &a;           // shared borrow
//! println!("{a} {b}");
//! ```
//!
//! # Shared XOR mutable (E0502)
//!
//! While a shared borrow is alive, the value cannot be mutated. Here
//! `push` may reallocate the buffer, which would leave `first` dangling.
//!
//! ```compile_fail,E0502
//! let mut v = vec![1, 2, 3];
//! let first = &v[0];
//! v.push(4);            // error[E0502]: cannot borrow `v` as mutable because it is also borrowed as immutable
//! println!("{first}");
//! ```
//!
//! Fix: end the shared borrow before mutating (non-lexical lifetimes end it at its last use), or copy the value out.
//!
//! ```
//! let mut v = vec![1, 2, 3];
//! let first = v[0];     // i32 is Copy: no borrow is kept
//! v.push(4);
//! assert_eq!(first, 1);
//! ```
//!
//! # Returning a reference to a local (E0106 / E0515)
//!
//! ```compile_fail,E0515
//! fn make() -> &'static str {
//!     let s = String::from("temp");
//!     &s                // error[E0515]: cannot return reference to local variable `s`
//! }
//! ```
//!
//! Fix: return the owned value (`-> String`).
//!
//! # Moving out of a borrowed value (E0507)
//!
//! ```compile_fail,E0507
//! struct User { name: String }
//! fn take_name(u: &User) -> String {
//!     u.name            // error[E0507]: cannot move out of `u.name` which is behind a shared reference
//! }
//! ```
//!
//! Fix: return `&str`, clone explicitly, or take `User` by value. For `&mut`
//! access, `std::mem::take` swaps in a default value.

// ANCHOR: move_copy_clone
/// `Copy` types are duplicated bit for bit on assignment. Other types are
/// *moved*, and `clone()` is an explicit, possibly expensive, deep copy.
#[must_use]
pub fn move_copy_clone() -> (i32, i32, String, String) {
    let x = 5;
    let y = x; // copy: both usable
    let s1 = String::from("data");
    let s2 = s1.clone(); // explicit heap allocation + memcpy
    (x, y, s1, s2)
}
// ANCHOR_END: move_copy_clone

// ANCHOR: borrow_params
/// Borrow when you only read. The caller keeps ownership.
#[must_use]
pub fn longest_line(text: &str) -> Option<&str> {
    text.lines().max_by_key(|l| l.len())
}

/// Borrow mutably when you modify in place without taking ownership.
pub fn normalize_in_place(names: &mut [String]) {
    for name in names.iter_mut() {
        let trimmed = name.trim();
        if trimmed.len() != name.len() {
            *name = trimmed.to_owned();
        }
        name.make_ascii_lowercase();
    }
}

/// Take ownership when you store or transform the value. The caller decides
/// whether to clone, and pays for it only when it needs to.
#[must_use]
pub fn into_shouting(mut s: String) -> String {
    s.make_ascii_uppercase(); // reuses the existing buffer: no allocation
    s.push('!');
    s
}
// ANCHOR_END: borrow_params

// ANCHOR: reborrow
/// Reborrowing: passing `&mut *r` (often implicit) lends the mutable borrow
/// for a shorter scope, so `r` is usable again afterwards.
pub fn push_twice(v: &mut Vec<u8>) {
    fn push_one(v: &mut Vec<u8>) {
        v.push(1);
    }
    push_one(v); // implicit reborrow: `&mut *v`
    push_one(v); // `v` is still usable
}
// ANCHOR_END: reborrow

// ANCHOR: partial_move
/// Destructuring can move some fields out and borrow others.
#[derive(Debug)]
pub struct Request {
    /// HTTP path.
    pub path: String,
    /// Body bytes.
    pub body: Vec<u8>,
}

/// Consumes the request and returns its parts without cloning them.
#[must_use]
pub fn split_request(req: Request) -> (String, usize) {
    let Request { path, body } = req; // both fields moved out; `req` is gone
    (path, body.len())
}

/// `std::mem::take` moves a value out of a `&mut` and leaves `Default` behind.
pub fn take_body(req: &mut Request) -> Vec<u8> {
    std::mem::take(&mut req.body)
}
// ANCHOR_END: partial_move

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copies_and_clones_are_independent() {
        let (x, y, s1, s2) = move_copy_clone();
        assert_eq!(x, y);
        assert_eq!(s1, s2);
        assert_ne!(
            s1.as_ptr(),
            s2.as_ptr(),
            "clone allocates a distinct buffer"
        );
    }

    #[test]
    fn borrow_examples() {
        assert_eq!(longest_line("a\nbbb\ncc"), Some("bbb"));
        let mut names = vec!["  Alice ".to_owned(), "BOB".to_owned()];
        normalize_in_place(&mut names);
        assert_eq!(names, ["alice", "bob"]);
    }

    #[test]
    fn owned_transform_reuses_buffer_when_capacity_allows() {
        let mut s = String::with_capacity(16);
        s.push_str("hey");
        let ptr = s.as_ptr();
        let out = into_shouting(s);
        assert_eq!(out, "HEY!");
        assert_eq!(
            out.as_ptr(),
            ptr,
            "no reallocation: capacity was sufficient"
        );
    }

    #[test]
    fn reborrow_and_partial_moves() {
        let mut v = Vec::new();
        push_twice(&mut v);
        assert_eq!(v, [1, 1]);

        let mut req = Request {
            path: "/a".into(),
            body: vec![1, 2, 3],
        };
        assert_eq!(take_body(&mut req), [1, 2, 3]);
        assert!(req.body.is_empty());
        assert_eq!(split_request(req), ("/a".to_owned(), 0));
    }
}
