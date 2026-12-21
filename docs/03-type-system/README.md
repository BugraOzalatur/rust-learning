# The Type System

## Overview

Rust's type system is static, strong and inferred within function bodies.
Its practical superpower is **making invalid states unrepresentable**: if
a value of a type exists, it is valid. This chapter covers the tools for
that and the dispatch mechanics behind traits.

Executable companions:
[`type_driven.rs`](../../examples/intermediate/src/type_driven.rs),
[`dispatch.rs`](../../examples/intermediate/src/dispatch.rs) and
[`typestate.rs`](../../patterns/rust-specific/src/typestate.rs).

## Static typing and inference

Inference is **local**: function signatures are always explicit (types,
lifetimes elided by rules), and inside bodies the compiler infers from use
(Hindley-Milner-style unification plus trait resolution). Signatures act as
contracts and keep errors local. When inference is ambiguous, annotate the
binding (`let v: Vec<u8> = ...collect();`) or use the turbofish
(`collect::<Vec<u8>>()`).

## Conversions

| Mechanism | Fallible? | Use |
|---|---|---|
| `From<T>` / `Into<U>` | No | Lossless, obvious conversions; `?` uses `From` to convert errors |
| `TryFrom` / `TryInto` | Yes (`Result`) | Narrowing (`u8::try_from(300u32)` fails), validated construction |
| `AsRef<T>` / `AsMut<T>` | No | Cheap reference-to-reference conversion in generic APIs (`impl AsRef<Path>`) |
| `Borrow<T>` | No | Like `AsRef`, but also promises that `Eq`/`Hash`/`Ord` agree, so `HashMap<String, V>` can be looked up with a `&str` |
| `FromStr` / `.parse()` | Yes | Parsing text |
| `as` | Never fails, may be **lossy** | Primitive casts; avoid for narrowing |
| Deref coercion | No | `&String` → `&str`, `&Box<T>` → `&T`, `&Vec<T>` → `&[T]` automatically |

Implement `From`, never `Into` directly; the blanket impl provides `Into`.

## Newtypes and smart constructors

A newtype wraps one value in a tuple struct. Combined with a **private
field** and a validating constructor, every instance satisfies the
invariant:

```rust,ignore
{{#include ../../examples/intermediate/src/type_driven.rs:newtype}}
```

Benefits: no `UserId`/`OrderId` mix-ups, validation in one place, the
orphan rule worked around (you can implement foreign traits on your
newtype), and zero runtime cost (`repr(transparent)` if the layout must
match exactly).

Type aliases (`type Result<T> = std::result::Result<T, MyError>;`) are just
names. They provide **no** type safety.

## Generics, trait bounds, associated types and const generics

```rust
use std::collections::HashMap;
use std::hash::Hash;

/// Generic over the key type, with bounds in a `where` clause.
fn count<T, I>(items: I) -> HashMap<T, usize>
where
    I: IntoIterator<Item = T>, // `Item` is an associated type of IntoIterator
    T: Eq + Hash,
{
    let mut map = HashMap::new();
    for item in items {
        *map.entry(item).or_insert(0) += 1;
    }
    map
}

/// Const generics: the array length is part of the type.
fn sum<const N: usize>(xs: [u32; N]) -> u32 {
    xs.iter().sum()
}

assert_eq!(count(["a", "b", "a"])["a"], 2);
assert_eq!(sum([1, 2, 3]), 6);
```

**Associated type or generic parameter?** Use an associated type when there
is *one* natural choice per implementing type (`Iterator::Item`). Use a
generic parameter when a type can implement the trait many times
(`From<T>`, `Add<Rhs>`).

## Zero-sized markers and PhantomData

`PhantomData<T>` tells the compiler that a type logically contains or uses
a `T` (this affects variance, auto traits and drop check) at no runtime
cost. Typical uses are unit-of-measure types and type-state markers:

```rust,ignore
{{#include ../../examples/intermediate/src/type_driven.rs:units}}
```

## The never type and uninhabited types

`!` is the type of expressions that never produce a value: `panic!()`,
`loop {}`, `return`, `continue`, `std::process::exit`. It coerces to any
type, which is why `let x: u32 = match o { Some(v) => v, None => return };`
works. Naming `!` in most positions is still unstable. On stable, use an
empty enum (`enum Never {}`) or `std::convert::Infallible`, for example in
`Result<T, Infallible>`, which can never be `Err`.

## Sized, unsized types and wide pointers

Most types are `Sized`. **Dynamically sized types** (DSTs) such as `str`,
`[T]` and `dyn Trait` have a size known only at runtime, so they are always
used behind a pointer that carries the missing information. These are
*wide* (fat) pointers: `&[T]` carries a length, and `&dyn Trait` carries a
vtable pointer. Generic parameters have an implicit `T: Sized` bound; write
`T: ?Sized` to also accept DSTs (`fn print<T: Display + ?Sized>(x: &T)`
accepts `&str`).

## Static vs dynamic dispatch, and enums

```rust,ignore
{{#include ../../examples/intermediate/src/dispatch.rs:static_dispatch}}
```
```rust,ignore
{{#include ../../examples/intermediate/src/dispatch.rs:dynamic_dispatch}}
```
```rust,ignore
{{#include ../../examples/intermediate/src/dispatch.rs:enum_dispatch}}
```

| Choose | When |
|---|---|
| **Generics** (`impl Trait` / `<T: Trait>`) | Hot paths, one concrete type per call site, when you want inlining |
| **`dyn Trait`** | Heterogeneous collections, plugin-like open sets, fewer monomorphized copies, faster compiles |
| **Enum** | Closed set you own; exhaustive `match`; no allocation; easy serialization |

### Dyn compatibility (formerly "object safety")

A trait can be used as `dyn Trait` only if the compiler can build a vtable
for it. Roughly: no generic methods, no `Self` in argument or return
position (except as a receiver), no associated consts, and not `Self: Sized`.
Methods can opt out with `where Self: Sized` and still keep the trait
dyn-compatible. `async fn` in traits currently makes a trait
dyn-incompatible.

## Variance (brief)

Variance decides when `F<'long>` may be used where `F<'short>` is expected.
`&'a T` is **covariant** in `'a` and `T`, so a longer-lived reference fits
where a shorter one is needed. `&'a mut T` is **invariant** in `T`;
otherwise you could write a short-lived reference into a long-lived slot.
`Cell<T>` and `UnsafeCell<T>` are invariant. `fn(T)` is **contravariant**
in `T`. This matters mainly when writing `unsafe` abstractions and choosing
`PhantomData` (Nomicon, "Subtyping and Variance").

## Higher-ranked trait bounds

`F: for<'a> Fn(&'a str) -> &'a str` means "F works for *every* lifetime
`'a`", not for one specific lifetime chosen by the caller. You mostly
meet this implicitly: `F: Fn(&str) -> &str` desugars to it.

## Coherence and the orphan rule

You can implement a trait for a type only if the **trait or the type is
local to your crate** (with some nuance for generics). This guarantees that
two crates can never provide conflicting impls. Workarounds: a newtype
wrapper, or an extension trait
([example](../../patterns/rust-specific/src/extension.rs)).

## Marker and auto traits

`Send`, `Sync`, `Unpin`, `UnwindSafe`/`RefUnwindSafe` and `Sized` are
implemented (or not) automatically based on a type's fields. `Copy`, `Eq`
and similar are opt-in markers with semantic contracts. Sealed traits
([example](../../patterns/rust-specific/src/sealed.rs)) restrict who may
implement a trait.

## Domain modeling checklist

- [ ] IDs are distinct newtypes, not bare `u64`/`String`.
- [ ] Validated values (`Email`, `NonEmptyString`, `Percent`) have private fields and `parse`/`try_new`.
- [ ] States with different data are enum variants, not `Option` fields that are "set only in state X".
- [ ] State machines with compile-time-known transitions use type-state; runtime-driven ones use enums.
- [ ] Money uses integer minor units or a decimal type, never `f64`.
- [ ] Units are encoded where mix-ups are plausible (`Duration`, not `u64` seconds).

## Official References

- Reference, "Types", "Subtyping and Variance", "Trait objects": <https://doc.rust-lang.org/reference/types.html>
- Reference, "Dyn compatibility": <https://doc.rust-lang.org/reference/items/traits.html#dyn-compatibility>
- Rust API Guidelines, "Type safety" (C-NEWTYPE, C-CUSTOM-TYPE): <https://rust-lang.github.io/api-guidelines/type-safety.html>
- Nomicon, "Subtyping and Variance", "Exotically Sized Types": <https://doc.rust-lang.org/nomicon/subtyping.html>
- `std::convert`: <https://doc.rust-lang.org/std/convert/index.html>
- RFC 1023, orphan rules (rebalancing coherence): <https://rust-lang.github.io/rfcs/1023-rebalancing-coherence.html>
