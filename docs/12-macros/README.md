# Macros

## Overview

Macros generate code at compile time. Rust has two kinds:

| | Declarative (`macro_rules!`) | Procedural |
|---|---|---|
| Input | Token trees matched against patterns | A `TokenStream` processed by Rust code |
| Kinds | Function-like `m!(..)` | Derive `#[derive(X)]`, attribute `#[x]`, function-like `x!(..)` |
| Where defined | Anywhere | A separate crate with `proc-macro = true` |
| Typical dependencies | None | `syn`, `quote`, `proc-macro2` |
| Compile-time cost | Low | Higher: the macro crate and `syn` must be compiled first |
| Error quality | Pattern-match failures | As good as you make them (spanned errors) |

Code: [`examples/macros`](../../examples/macros/src/lib.rs) (declarative
macros plus tests) and
[`examples/macros-derive`](../../examples/macros-derive/src/lib.rs) (a
derive). 15 tests in total, including 3 `compile_fail` doctests. Each was
checked separately to fail with the intended error message, not some other
error.

**Prefer, in order:** a function → a generic function or trait → a
declarative macro → a procedural macro. Macros are justified when you need
something functions can't do: variadic arguments, new items (types or
impls), compile-time code generated from type definitions, or
domain-specific syntax.

## Declarative macros

### Repetition and counting

```rust,ignore
{{#include ../../examples/macros/src/declarative.rs:hash_map}}
```

| Fragment | Matches |
|---|---|
| `$x:expr` | An expression |
| `$t:ty` | A type |
| `$i:ident` | An identifier |
| `$p:pat` | A pattern |
| `$l:literal` | A literal |
| `$b:block` | `{ ... }` |
| `$v:vis` | Visibility, possibly empty |
| `$m:meta` | Attribute contents (`derive(Debug)`, doc comments) |
| `$tt:tt` | A single token tree: the most flexible fragment |
| `$( ... ),*` / `+` / `?` | Zero or more, one or more, or optional, with a separator |

Techniques shown:

- **`$crate::`** refers to the defining crate from inside an expansion, so `count!` works without the caller importing it.
- **A recursive "tt muncher"** (`count!`) peels one token tree per step. Recursion depth is limited (default `recursion_limit` is 128), so use it for small inputs.
- **`$(,)?`** accepts a trailing comma.
- **`{{ ... }}`**: the outer braces are the macro's delimiter, and the inner braces make a block expression with its own scope.
- **Each `$key` is pasted, not evaluated in advance**, but each one appears exactly once in the expansion, so side effects run once (test `expressions_are_evaluated_once`). If a macro uses an argument twice, bind it to a local first.

### Generating items

```rust,ignore
{{#include ../../examples/macros/src/declarative.rs:newtype}}
```

This generates a type, constructor, accessor, `Display` and `TryFrom` for
each validated newtype (see [type-driven design](../03-type-system/README.md)).
Doc comments pass through `$(#[$meta:meta])*`.

### Control flow

```rust,ignore
{{#include ../../examples/macros/src/declarative.rs:ensure}}
```

Only a macro can `return` from the *calling* function. `From::from`
converts the message into whatever error type the function returns.

### Hygiene

```rust,ignore
{{#include ../../examples/macros/src/declarative.rs:hygiene}}
```

Local variables created inside a `macro_rules!` expansion live in their own
syntax context, so the macro's `tmp` can't capture the caller's `tmp`
(test `hygiene_prevents_name_capture`). This hygiene covers **local
variables and labels only**. Item paths (functions, types, traits) resolve
at the call site. That is why exported macros write
`::std::collections::HashMap` and `::core::result::Result` rather than
`HashMap` or `Result`, which the caller might have shadowed.

### Scope and export

- `#[macro_export]` places the macro at the **crate root**: `my_crate::hash_map!`, whatever module it is defined in.
- Within a crate, `macro_rules!` is textually scoped: it must be defined *before* use, in file order. Alternatively, write `pub(crate) use my_macro;` after the definition to give it path-based scoping.

## Procedural macros: a derive

**Problem.** `#[derive(Debug)]` on a struct holding a password prints the
password into logs (see [error handling](../06-error-handling/README.md)
and AGENTS.md rule 8).

```rust,ignore
{{#include ../../examples/macros-derive/src/lib.rs:derive}}
```

Usage and output ([tests](../../examples/macros/tests/redacted_debug.rs)):

```rust,ignore
#[derive(RedactedDebug)]
struct Credentials { user: String, #[redact] password: String, retries: u8 }
// {:?} → Credentials { user: "ada", password: <redacted>, retries: 3 }
```

Design points:

- **Build on `std`.** `debug_struct` / `debug_tuple` handle `{:#?}` pretty-printing for free.
- **Report errors with spans.** `syn::Error::new_spanned(..).into_compile_error()` puts the error on the user's code. Never `panic!` in a proc macro; that produces an unhelpful "proc macro panicked" message.
- **Reject what you don't support** (enums, `#[redact(args)]`) instead of silently ignoring it. A typo would otherwise leak secrets.
- **Handle generics:** `split_for_impl()`.
- **A known side effect.** rustc's `dead_code` lint ignores std's own `#[derive(Debug)]` when deciding whether a field is used, but not custom derives. A redacted field that is never read elsewhere gets a "never read" warning. In real code the secret is read (to authenticate), so this rarely matters.

### Crate structure

```text
examples/macros-derive   proc-macro = true; depends on syn, quote, proc-macro2
examples/macros          re-exports the derive (`pub use macros_derive::RedactedDebug`)
                         and holds the tests, since a proc-macro crate can't use its own macros
```

`syn` is used with `default-features = false` and only the features needed
(`derive`, `parsing`, `printing`, `proc-macro`). The full syntax tree
(`full` feature) is needed only for macros that parse function bodies or
arbitrary items. The lockfile already contained syn 3.0.10 (through serde
and clap), so this added no new version.

## Debugging macros

| Tool | Use |
|---|---|
| `cargo expand` (`cargo install cargo-expand`; needs nightly rustfmt for pretty output) | Shows code after macro expansion |
| `trace_macros!(true);` (nightly) | Traces `macro_rules!` matching |
| `compile_fail` doctests / `trybuild` | Test the errors your macro produces |
| `proc_macro2` + unit tests on `expand()` | Test proc-macro logic as a normal function, without the compiler |

## Common Mistakes

| Mistake | Fix |
|---|---|
| A macro where a generic function would do | Write the function; it's type-checked, documented and easier to debug |
| Unqualified paths in exported macros (`Vec`, `Option`) | `::std::vec::Vec`, `$crate::...` |
| Using `$x:expr` twice (double evaluation) | `let x = $x;` once |
| `panic!`/`unwrap` in a proc macro | `syn::Error` with a span |
| Heavy proc macros on hot build paths | Measure compile time (`cargo build --timings`); disable default features of `syn` |
| Generating `unsafe` from user input without validation | Validate at expansion time; emit `compile_error!` |

## Official References

- The Rust Reference, "Macros by example": <https://doc.rust-lang.org/reference/macros-by-example.html>
- The Rust Reference, "Procedural macros": <https://doc.rust-lang.org/reference/procedural-macros.html>
- The Little Book of Rust Macros: <https://veykril.github.io/tlborm/>
- `syn`: <https://docs.rs/syn> · `quote`: <https://docs.rs/quote>
- `cargo-expand`: <https://github.com/dtolnay/cargo-expand>
