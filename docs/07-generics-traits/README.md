# Generics and Traits: Design and Implementation

## Overview

The [type system chapter](../03-type-system/README.md) covers the
mechanics: bounds, static vs dynamic dispatch, coherence, markers and
variance. This chapter is about **designing** traits and **implementing**
standard traits so that they behave correctly with the rest of the
ecosystem.

Code: [`examples/traits`](../../examples/traits/src/lib.rs), 14 tests.
Related: [extension traits and sealed traits](../14-design-patterns/README.md)
in the pattern catalog.

## Associated type or generic parameter?

```rust,ignore
{{#include ../../examples/traits/src/assoc.rs:assoc_vs_generic}}
```

| Question | Associated type (`type Output`) | Type parameter (`Trait<T>`) |
|---|---|---|
| How many impls per implementing type? | **One** | Many, one per `T` |
| Who chooses the type? | The implementor | The caller, or inference from arguments |
| Bounds at use sites | `D: Decode`, then `D::Output` | `S: Scale<f64>` |
| Std examples | `Iterator::Item`, `Deref::Target`, `Add::Output` | `From<T>`, `Add<Rhs>`, `PartialEq<Rhs>` |

Rule of thumb: if, for a given implementing type, there is only one
sensible answer, make it an associated type. `Add<Rhs>` uses **both**:
the right-hand side is a parameter (so `Cents * i64` and `Cents * Cents`
could both exist), and the output is associated (fixed for each pair).

**Associated constants** (`const FORMAT: &'static str`) give per-type
values that are available without an instance and can be used in
`const` contexts.

## Implementing `Iterator` properly

```rust,ignore
{{#include ../../examples/traits/src/iter.rs:steps}}
```

Only `next` is required, but a good iterator also provides:

| Item | Why |
|---|---|
| Accurate `size_hint` | `collect`, `extend` and `Vec::from_iter` pre-allocate from the lower bound (see the [allocation counts](../04-memory-management/allocations.md)) |
| `ExactSizeIterator` | `.len()`; requires the hint to be exact. Implementing it with a wrong hint is a logic bug that unsafe code is *not* allowed to rely on |
| `DoubleEndedIterator` | `.rev()`, `.next_back()`, `rfind`, `rposition` |
| `FusedIterator` | Promises to keep returning `None` after the first `None`, so `.fuse()` costs nothing |
| Overridden `nth`, `count`, `last`, `fold` | The defaults call `next` repeatedly; overrides can be O(1) |

`Steps` is checked against `std`'s `step_by` for 576 combinations of
start, end and step, including `rev()`, `nth()` and mixed front/back
iteration. Note the overflow guard at the top of the `u64` range.

## Generic associated types: lending iterators

```rust,ignore
{{#include ../../examples/traits/src/gat.rs:lending}}
```

`Iterator::Item` cannot depend on the lifetime of `&mut self` in `next`,
so items can't borrow from the iterator. GATs (stable since 1.65) let the
associated type take a lifetime parameter. The cost is ergonomics: there is
no `for` loop support, no std adapters, and only one item can be alive at a
time. Use a GAT when borrowing from the producer is essential (overlapping
mutable windows, reusable parse buffers, database cursors).

## Operator overloading

```rust,ignore
{{#include ../../examples/traits/src/ops.rs:money}}
```

Guidelines:

- Implement operators only when the meaning is **unsurprising** (`+` on money, vectors or durations), and only the meaningful ones: `Cents * i64` yes, `Cents * Cents` no.
- **Operators can't return `Result`.** For fallible operations, either panic loudly (as here, for invariant violations) or provide named methods such as `checked_add`.
- **Integer overflow** panics in debug builds and wraps in release (*guarantee*: overflow is not UB, and the behaviour is controlled by `overflow-checks`). Use `checked_*`, `saturating_*` or `wrapping_*` to make the intent explicit.
- Implement `Sum` and `Product` for both `T` and `&T`, so `iter().sum()` and `into_iter().sum()` both work.
- For non-`Copy` types, also implement `Add<&T> for &T` to avoid forced clones.

## `Borrow`, `Eq` and `Hash`: the map key contract

```rust,ignore
{{#include ../../examples/traits/src/keys.rs:borrow}}
```
```rust,ignore
{{#include ../../examples/traits/src/keys.rs:case_insensitive}}
```

| Trait | Contract (violations are logic bugs, not UB) |
|---|---|
| `Eq` + `Hash` | `a == b` ⇒ `hash(a) == hash(b)` |
| `Ord` | Total order, consistent with `Eq`: `a.cmp(b) == Equal` ⇔ `a == b` |
| `PartialOrd` with `Ord` | `partial_cmp` returns `Some(cmp)` |
| `Borrow<Q>` | `Eq`, `Hash` and `Ord` of the owned type and of `Q` give identical results |
| `AsRef<T>` | Cheap reference conversion; **no** equality or hash contract |

Breaking these doesn't cause UB, but `HashMap`, `BTreeMap` and sorting will
silently misbehave: lost entries, failed lookups, or a panic. Derive these
traits whenever possible. When you write them by hand, write a test that
checks the contract (`eq_and_hash_are_consistent`).

## Trait objects in practice

```rust,ignore
{{#include ../../examples/traits/src/dyn_traits.rs:dyn_compat}}
```
```rust,ignore
{{#include ../../examples/traits/src/dyn_traits.rs:upcast}}
```

- **`where Self: Sized`** excludes a method from the vtable. The trait stays dyn-compatible, and the method is still usable on concrete types.
- **Trait upcasting** (`&dyn Shape` → `&dyn Describe`) is stable since Rust 1.86. It is verified here with rustc 1.100.1.
- **Downcasting** through `Any` works only for `'static` types. If you match on concrete types often, use an [enum instead](../03-type-system/README.md#static-vs-dynamic-dispatch-and-enums).

## Choosing generic signatures

| Signature | Meaning | Use when |
|---|---|---|
| `fn f(x: impl AsRef<str>)` | Generic; any type convertible to `&str` | Ergonomic APIs that take paths or strings |
| `fn f<T: Trait>(x: T)` | Generic; caller picks `T`; can be named with turbofish | You need the type name for several arguments or bounds |
| `fn f(x: &dyn Trait)` | One compiled copy; dynamic dispatch | Binary size or compile time matters more than inlining |
| `fn f() -> impl Trait` | Hides a single concrete return type | Iterators, closures, futures |
| `fn f() -> Box<dyn Trait>` | Different types on different paths | Plugin-style or runtime choice |
| `fn into_x(self)` + `impl From<A> for X` | Conversions | Prefer implementing `From`; `Into` comes for free |

**Monomorphization cost.** Every distinct `T` compiles another copy of a
generic function. In large generic functions, move the type-independent
body into a non-generic inner function:

```rust
use std::path::Path;

pub fn read_config(path: impl AsRef<Path>) -> std::io::Result<String> {
    fn inner(path: &Path) -> std::io::Result<String> {
        std::fs::read_to_string(path)
    }
    inner(path.as_ref()) // only this one-line shim is duplicated per T
}
# let _ = read_config("missing.toml");
```

## Common Mistakes

| Mistake | Fix |
|---|---|
| A trait with a single implementation "for testability" | Use a concrete type plus fakes (AGENTS.md rule 14) |
| `T: Clone + Debug + Send + Sync + 'static` on everything | Bound only what the function body needs; put bounds on impls, not on struct definitions |
| Hand-written `PartialEq` without matching `Hash` | Derive both, or test the contract |
| `Deref` to fake inheritance (`impl Deref for Manager { Target = Employee }`) | Composition plus explicit delegation; `Deref` is for smart pointers |
| `ExactSizeIterator` with an approximate `size_hint` | Implement it only when the count is exact |
| A generic method on a trait meant for `dyn` | `where Self: Sized`, or take `&dyn Trait` arguments |
| Blanket `impl<T: Display> MyTrait for T` in a library | Blocks downstream impls for any type that might implement `Display`; consider it carefully |

## Official References

- The Rust Book, "Advanced Traits": <https://doc.rust-lang.org/book/ch20-02-advanced-traits.html>
- Rust API Guidelines, interoperability (C-COMMON-TRAITS etc.): <https://rust-lang.github.io/api-guidelines/interoperability.html>
- `std::iter` module docs ("Implementing Iterator"): <https://doc.rust-lang.org/std/iter/index.html>
- `std::borrow::Borrow` (the key contract): <https://doc.rust-lang.org/std/borrow/trait.Borrow.html>
- `std::hash::Hash` ("Hash and Eq"): <https://doc.rust-lang.org/std/hash/trait.Hash.html>
- GATs stabilization announcement (Rust 1.65): <https://blog.rust-lang.org/2022/11/03/Rust-1.65.0.html>
- Trait upcasting (Rust 1.86): <https://blog.rust-lang.org/2025/04/03/Rust-1.86.0.html>
