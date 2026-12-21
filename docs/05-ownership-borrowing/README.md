# Ownership and Borrowing

## Overview

Ownership is Rust's central idea. It replaces both manual `free` and
garbage collection with compile-time rules. This chapter goes from
beginner rules to borrow-checker internals. Each invalid example shows the
**real compiler error** and is kept as a `compile_fail` doctest in
[`examples/intermediate/src/ownership.rs`](../../examples/intermediate/src/ownership.rs),
so `cargo test --doc` fails if the compiler ever starts accepting it.

## Beginner level: the three rules

1. Each value has exactly **one owner** at a time.
2. When the owner goes out of scope, the value is **dropped**: its memory
   and resources are freed.
3. You can **borrow** a value without owning it: **many shared** borrows
   (`&T`) **or one mutable** borrow (`&mut T`) at a time, never both.

Rule 3 is often summarized as **"shared XOR mutable"** (aliasing XOR
mutability).

## Move, copy and clone

```rust,ignore
{{#include ../../examples/intermediate/src/ownership.rs:move_copy_clone}}
```

| | What happens on `let b = a;` | Old binding usable? | Cost |
|---|---|---|---|
| **Move** (default) | Bitwise copy of the stack part; ownership transfers | No | `memcpy` of the handle (e.g. 24 bytes for `String`); often elided |
| **Copy** (`i32`, `bool`, `&T`, tuples and arrays of `Copy` types) | Bitwise copy | Yes | Same as a move |
| **Clone** (`a.clone()`) | Calls `Clone::clone`, typically a deep copy | Yes | Can allocate; **explicit** on purpose |

A type can be `Copy` only if it has no `Drop` impl and all its fields are
`Copy`. Anything that owns a resource (heap memory, a file handle) can't
be `Copy`, because two bitwise copies would free the resource twice.

## Errors you will meet, and what they mean

### E0382: use after move

Captured verbatim from `rustc 1.100.1 --edition 2024` (file `e1.rs`):

```text
error[E0382]: borrow of moved value: `a`
 --> e1.rs:4:16
  |
2 |     let a = String::from("hi");
  |         - move occurs because `a` has type `String`, which does not implement the `Copy` trait
3 |     let b = a;
  |             - value moved here
4 |     println!("{a}");
  |                ^ value borrowed here after move
  |
help: consider cloning the value if the performance cost is acceptable
  |
3 |     let b = a.clone();
  |              ++++++++
```

The compiler suggests `clone()` because it's always *possible*. It is not
always the *right* fix.

**Root cause.** Two owners of one heap buffer would free it twice.
**Fixes, in order of preference:** borrow (`let b = &a;`); restructure so
the value is used before it moves; clone if two independent copies are
genuinely needed.

### E0502 / E0499: conflicting borrows

Captured verbatim (file `e2.rs`):

```text
error[E0502]: cannot borrow `v` as mutable because it is also borrowed as immutable
 --> e2.rs:4:5
  |
3 |     let first = &v[0];
  |                  - immutable borrow occurs here
4 |     v.push(4);
  |     ^^^^^^^^^ mutable borrow occurs here
5 |     println!("{first}");
  |                ----- immutable borrow later used here
```

**Root cause.** This is iterator invalidation, a classic C++ bug: `push`
may reallocate and leave `first` dangling. **Fix:** copy the value out
(`let first = v[0];` for `Copy` types), or finish using `first` before the
mutation. Non-lexical lifetimes (NLL) end a borrow at its **last use**, not
at the end of the scope.

### E0597 / E0515: references outliving data

```text
error[E0515]: cannot return reference to local variable `s`
```

**Fix:** return the owned value (`String`), not a reference to a value that
dies at the end of the function.

### E0507: moving out of a borrow

```text
error[E0507]: cannot move out of `u.name` which is behind a shared reference
```

**Fixes:** return `&str` (`&u.name`), clone it explicitly, take `self`
by value, or use `std::mem::take`/`replace` when you have `&mut`.

## Choosing parameter types

```rust,ignore
{{#include ../../examples/intermediate/src/ownership.rs:borrow_params}}
```

| Parameter | When | Caller cost |
|---|---|---|
| `&T`, `&str`, `&[T]` | Read only | None |
| `&mut T`, `&mut [T]` | Modify in place | None |
| `T` (owned) | You store it, transform it or send it to another thread | Moves; caller clones only if it still needs the value |
| `impl Into<String>` | Constructors that store a string and should accept `&str` or `String` | Allocates only if given `&str` |
| `impl AsRef<Path>` | File APIs | None |

**Anti-pattern:** `fn f(s: &String)` or `fn f(v: &Vec<T>)`. Take `&str` or
`&[T]` instead, which accept more inputs and are one less indirection
(clippy: `ptr_arg`).

## Intermediate level

### Reborrowing

Passing a `&mut T` to a function that takes `&mut T` does not move the
reference. The compiler inserts a **reborrow** `&mut *r` with a shorter
lifetime, so the original is usable again afterwards.

```rust,ignore
{{#include ../../examples/intermediate/src/ownership.rs:reborrow}}
```

### Partial moves and destructuring

```rust,ignore
{{#include ../../examples/intermediate/src/ownership.rs:partial_move}}
```

### Lifetimes

A lifetime annotation (`'a`) **does not** change how long anything lives.
It states a relationship that the compiler then checks: "the returned
reference is valid only while both inputs are".

```rust,ignore
{{#include ../../examples/intermediate/src/lifetimes.rs:explicit}}
```

Use **separate** lifetimes when the output borrows from only one input.
Callers then get more flexibility:

```rust,ignore
{{#include ../../examples/intermediate/src/lifetimes.rs:independent}}
```

**Elision rules** (Reference, "Lifetime elision"): (1) each elided input
reference gets its own lifetime; (2) if there is exactly one input
lifetime, it is used for all outputs; (3) if there is `&self` or
`&mut self`, its lifetime is used for all outputs. When none of these
applies, you must annotate.

**Structs that borrow** carry a lifetime parameter. This is the basis of
zero-copy parsing:

```rust,ignore
{{#include ../../examples/intermediate/src/lifetimes.rs:borrowing_struct}}
```

`'static` means "can live for the rest of the program if needed". It is
satisfied by owned data with no borrows (`String: 'static`) and by
references to statics. `T: 'static` does **not** mean "lives forever".

## Expert level

### What the borrow checker actually checks

The borrow checker runs on MIR (see the
[compilation pipeline](../02-language-internals/compilation-pipeline.md#why-the-borrow-checker-runs-on-mir)).
For every borrow it computes the set of program points where the borrow
is **live**, meaning it may still be used later. A conflicting access
(a write, a move or a `&mut` borrow) at a point where a borrow is live is
an error. Moves and initialization are tracked per path, which is why
"use of possibly-uninitialized" errors exist.

Known false positives of the current analysis (NLL), such as the
conditional return of a borrow from a function ("NLL problem case #3"),
are what the experimental Polonius analysis aims to accept. Until then,
work around them, for example by checking with `contains_key` before
calling `get_mut`.

### Two-phase borrows

`v.push(v.len())` compiles even though `push` takes `&mut v` and `v.len()`
borrows `v` immutably. Autoref method calls use **two-phase borrows**: the
`&mut` is reserved first and activated only after the arguments are
evaluated.

### Drop check

A generic type with a `Drop` impl could access its borrowed data while it
is being dropped. The **drop checker** therefore requires that borrowed
data strictly outlive such values. std uses the unstable
`#[may_dangle]` attribute to relax this for types like `Vec<T>` that only
drop their `T`s. Your own `Drop` types get the strict rule, which
occasionally shows up as "borrowed value does not live long enough" when
the drop order is wrong.

### Temporary lifetimes

Temporaries live until the end of the enclosing **statement**. So
`let r = &String::from("x");` works (temporary lifetime extension),
whereas `let r = String::from("x").as_str();` fails: the `String` dies at
the `;`. Edition 2024 shortened the lifetime of temporaries in tail
expressions and in `if let` scrutinees, which fixes deadlocks such as an
`if let Some(x) = mutex.lock().unwrap().get()` whose guard used to live
until the end of the whole `if`/`else`.

### Ownership across threads and async

`thread::spawn` requires `F: 'static + Send`: the thread may outlive the
caller, so it cannot borrow from the caller's stack. Choose
`thread::scope` (which can borrow, because all threads are joined before
the scope returns), move owned data in, or share with `Arc`.

Across `.await`, every local that is live at the await point becomes a
field of the future's state machine. If the future is sent to a
multi-threaded runtime, those locals must be `Send`. A
`std::sync::MutexGuard` (which is `!Send`) held across `.await` is the
classic error. Drop the guard before the `.await`, or use
`tokio::sync::Mutex` when the lock really must be held across it.

## Alternative designs when the borrow checker says "no"

Before adding `.clone()` or `Rc<RefCell<_>>`, consider:

| Situation | Idiomatic design |
|---|---|
| Graph or tree with back-references | Indices into a `Vec` (arena), or `Rc` + `Weak` for parents ([example](../../examples/intermediate/src/smart_pointers.rs)) |
| Need to mutate two fields of `self` at once | Borrow the fields separately (`let (a, b) = (&mut self.a, &mut self.b);`); the borrow checker tracks disjoint fields |
| Need two elements of a slice mutably | `split_at_mut`, `get_disjoint_mut` (stable since 1.86), or swap through indices |
| A method borrows all of `self` but only needs part of it | Make it a free function taking only the fields, or split the struct |
| Want to move a value out of `&mut` | `std::mem::take` / `replace` / `Option::take` |
| Callback needs mutable access to its owner | Pass the state as a parameter to the callback instead of capturing it |
| Long-lived cache handing out references | Return owned values or `Arc<T>`, or use keys and lookups |

## Performance implications

- Moves are cheap (copies of the stack part) and are often elided entirely.
- Borrowing is free at runtime; lifetimes don't exist after compilation.
- `clone()` cost depends on the type: `Arc::clone` is an atomic increment,
  while `Vec::clone` allocates and copies.
- `RefCell` and `Mutex` move borrow checking to runtime (a flag check or a
  lock) and can fail at runtime.

## Exercises

1. Write `fn first_word(s: &str) -> &str` and explain which elision rule applies.
2. Make `fn longest<'a>(a: &'a str, b: &'a str) -> &'a str` fail to compile at a call site by dropping one argument early, then fix it.
3. Implement a `Graph` with `Vec<Node>` and `usize` edges that supports `add_edge(a, b)` and `neighbors(a)` without `Rc`.

## Official References

- Rust Book, ch. 4 "Understanding Ownership" and ch. 10.3 "Validating References with Lifetimes": <https://doc.rust-lang.org/book/ch04-00-understanding-ownership.html>
- Reference, "Lifetime elision": <https://doc.rust-lang.org/reference/lifetime-elision.html>
- Reference, "Temporary scopes": <https://doc.rust-lang.org/reference/destructors.html#temporary-scopes>
- RFC 2094 (NLL): <https://rust-lang.github.io/rfcs/2094-nll.html>
- rustc dev guide, "Two-phase borrows": <https://rustc-dev-guide.rust-lang.org/borrow_check/two_phase_borrows.html>
- Nomicon, "Drop Check": <https://doc.rust-lang.org/nomicon/dropck.html>
- Compiler error index: <https://doc.rust-lang.org/error_codes/>
