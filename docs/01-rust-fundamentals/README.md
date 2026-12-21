# Rust Fundamentals

## Overview

This chapter covers the core syntax and semantics you need before ownership
makes sense. Every code block marked *tested* is included directly from
[`examples/beginner`](../../examples/beginner/src/lib.rs), and
`cargo test -p beginner-examples` runs it.

> In the rendered book, code blocks are pulled in with mdBook `\{{#include}}`
> anchors. On GitHub you will see the directive; follow the source link
> next to it.

## Prerequisites

Any programming experience. Install Rust with `rustup` (see
<https://rustup.rs>), then run `cargo run -p beginner-examples --example tour`.

## Variables, mutability, constants and shadowing

Bindings are **immutable by default**. `mut` is opt-in, which makes the
places where state changes stand out.

*Tested:* [`variables.rs`](../../examples/beginner/src/variables.rs)
```rust,ignore
{{#include ../../examples/beginner/src/variables.rs:mutability}}
```

`const` values are inlined at each use; a `static` has one fixed address.

```rust,ignore
{{#include ../../examples/beginner/src/variables.rs:constants}}
```

**Shadowing** (`let x = ...; let x = ...;`) creates a *new* binding, which
may have a different type. It is idiomatic for step-by-step refinement such
as trim → parse. It is not mutation: the old value still exists, it just
can't be named any more.

```rust,ignore
{{#include ../../examples/beginner/src/variables.rs:shadowing}}
```

## Primitive and compound types

| Category | Types | Notes |
|---|---|---|
| Signed integers | `i8` `i16` `i32` `i64` `i128` `isize` | `isize` = pointer width |
| Unsigned integers | `u8` … `u128` `usize` | `usize` is the type for indices and lengths |
| Floats | `f32` `f64` | IEEE-754; `NaN != NaN`, so floats are `PartialEq` but not `Eq` |
| Boolean | `bool` | 1 byte; only `0` and `1` are valid bit patterns |
| Character | `char` | a Unicode scalar value, 4 bytes; **not** a byte |
| Unit | `()` | zero-sized; the "no value" type of statements |
| Tuple | `(i32, &str)` | fixed size, mixed types |
| Array | `[u8; 4]` | fixed size `N` known at compile time, stored inline |
| Slice | `[T]`, used as `&[T]` | dynamically sized view: pointer plus length |
| String slice | `str`, used as `&str` | guaranteed-UTF-8 slice |

### Integer overflow

Overflow **panics in debug builds** and **wraps in release builds**
(controlled by the `overflow-checks` profile setting). Overflow is never
undefined behaviour in Rust. When overflow is possible, say which
semantics you want:

```rust,ignore
{{#include ../../examples/beginner/src/variables.rs:overflow}}
```

Numeric conversions: `u64::from(x)` and `.into()` are lossless,
`u8::try_from(x)` is checked, and `x as u8` truncates silently, so use it
only when truncation is intended.

## Functions, expressions and statements

Rust is expression-oriented. Blocks, `if`, `match` and `loop` produce
values. A trailing expression without `;` is the block's value. Adding
`;` turns it into a statement of type `()`, which is a common source of
"expected `i32`, found `()`" errors.

*Tested:* [`control_flow.rs`](../../examples/beginner/src/control_flow.rs)
```rust,ignore
{{#include ../../examples/beginner/src/control_flow.rs:if_expression}}
```

`loop` can return a value with `break value`:

```rust,ignore
{{#include ../../examples/beginner/src/control_flow.rs:loop_value}}
```

Labelled loops exit nested loops without flag variables:

```rust,ignore
{{#include ../../examples/beginner/src/control_flow.rs:labels}}
```

## Pattern matching

`match` is **exhaustive**: the compiler rejects a `match` that misses a
case. Arms are tried in order. Patterns can destructure, bind with `@`,
match ranges and carry guards.

```rust,ignore
{{#include ../../examples/beginner/src/control_flow.rs:match_guards}}
```

`if let`, `while let` and `let ... else` handle the one-pattern cases:

```rust,ignore
{{#include ../../examples/beginner/src/data_modeling.rs:option_patterns}}
```

## Structs, enums, methods and associated functions

*Tested:* [`data_modeling.rs`](../../examples/beginner/src/data_modeling.rs)

```rust,ignore
{{#include ../../examples/beginner/src/data_modeling.rs:struct}}
```

The receiver says what a method does with its value: `&self` reads it,
`&mut self` modifies it in place, and `self` consumes it. Functions without
a receiver are *associated functions*, such as `Rectangle::new`.

Enums are sum types: each variant can carry different data, and `match`
forces you to handle all of them.

```rust,ignore
{{#include ../../examples/beginner/src/data_modeling.rs:enum}}
```

## Strings

`String` is an owned, growable UTF-8 buffer on the heap. `&str` is a
borrowed view into UTF-8 bytes stored anywhere: a `String`, the binary's
read-only data (literals) or a slice of either.

| You need to… | Use |
|---|---|
| read text in a function parameter | `&str` (accepts `&String` via deref coercion) |
| return newly built text | `String` |
| store text in a struct that owns it | `String` |
| sometimes modify, usually not | `Cow<'_, str>` ([example](../../examples/intermediate/src/smart_pointers.rs)) |
| deal with OS paths or file names | `Path` / `PathBuf` / `OsStr`, which are **not** guaranteed UTF-8 |
| interoperate with C | `CStr` / `CString` |

*Tested:* [`strings.rs`](../../examples/beginner/src/strings.rs)
```rust,ignore
{{#include ../../examples/beginner/src/strings.rs:utf8}}
```

`s.len()` is the length in **bytes**. Slicing at a non-character
boundary panics. Use `chars()` or `char_indices()` to work with
characters. For user-perceived characters (grapheme clusters), use the
`unicode-segmentation` crate.

## Collections and iterators

*Tested:* [`collections.rs`](../../examples/beginner/src/collections.rs)
```rust,ignore
{{#include ../../examples/beginner/src/collections.rs:word_frequency}}
```

The entry API does one hash lookup where `contains_key` followed by
`insert` would do two. `HashMap` iteration order is randomized per
process (DoS-resistant SipHash with random keys), so sort before you
produce output that must be deterministic:

```rust,ignore
{{#include ../../examples/beginner/src/collections.rs:top_n}}
```

## Modules, visibility, crates and workspaces

| Concept | Meaning |
|---|---|
| **Package** | A `Cargo.toml` with one or more crates |
| **Crate** | A compilation unit: a library (`src/lib.rs`) or a binary (`src/main.rs`, `src/bin/*.rs`) |
| **Module** | A namespace inside a crate: `mod foo;` loads `foo.rs` or `foo/mod.rs` |
| **Workspace** | Several packages sharing one `Cargo.lock` and one `target/` (this repository is one) |

Items are **private to their module by default**. `pub` exports an item;
`pub(crate)` exposes it within the crate only; `pub(super)` exposes it to
the parent module. Privacy is at the module level, not the type level:
code in the same module can read private fields.

Modern layout (Rust 2018+): prefer `src/network.rs` plus
`src/network/tcp.rs` over `src/network/mod.rs`. Both work; be
consistent. See `docs/13-architecture` for project layouts.

## Documentation comments and attributes

- `///` documents the next item and `//!` documents the enclosing module
  or crate. Code blocks inside them are **doctests**, run by `cargo test`.
- `#[derive(...)]` generates trait impls; `#[must_use]` warns when a return
  value is ignored; `#[cfg(test)]` and `#[cfg(target_os = "linux")]` enable
  conditional compilation; `#[deprecated]` warns users of an item.

## Common Mistakes

| Mistake | Symptom | Fix |
|---|---|---|
| Trailing `;` on the return expression | `expected i32, found ()` | Remove the `;` |
| Indexing a `String` with `s[0]` | `the type str cannot be indexed by {integer}` | `s.chars().next()` or `s.as_bytes()[0]` |
| `x as u8` on large values | Silent truncation | `u8::try_from(x)?` |
| Relying on `HashMap` order | Flaky tests | Sort, or use `BTreeMap` |
| Comparing floats with `==` | Flaky results | Compare with a tolerance; `total_cmp` for sorting |

## Exercises

1. Extend `http_class` to return `"retry later"` for 503 with a `Retry-After` header (add a parameter).
2. Write `fn initials(name: &str) -> String` that handles multi-byte characters. Add tests with `"Élodie Ünal"`.
3. Change `word_frequency` to be case-insensitive without allocating for words that are already lowercase. Hint: `Cow`.

Solutions: [Exercise Solutions](solutions.md). Next: [The Standard Library](std-library.md).

## Summary

Immutability by default, expressions everywhere, exhaustive pattern
matching, explicit numeric semantics and UTF-8 strings are the foundations.
Continue with [Ownership and borrowing](../05-ownership-borrowing/README.md).

## Official References

- The Rust Book, ch. 3–8: <https://doc.rust-lang.org/book/>
- Rust by Example: <https://doc.rust-lang.org/rust-by-example/>
- Reference, "Expressions" and "Patterns": <https://doc.rust-lang.org/reference/expressions.html>
- `std::string::String`: <https://doc.rust-lang.org/std/string/struct.String.html>
- `std::collections` (choosing a collection): <https://doc.rust-lang.org/std/collections/index.html>
