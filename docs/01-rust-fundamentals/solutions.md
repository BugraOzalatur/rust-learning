# Exercise Solutions: Fundamentals

Solutions to the [exercises](README.md#exercises) of the fundamentals chapter. Try them first.
The code is in `examples/beginner/src/solutions.rs`, and its tests are the specification.

## 1. `http_class` with `Retry-After`

Model the optional header as `Option<Duration>` and match on the tuple. The original function
handles every other case:

```rust,ignore
{{#include ../../examples/beginner/src/solutions.rs:retry_after}}
```

## 2. Unicode-aware initials

```rust,ignore
{{#include ../../examples/beginner/src/solutions.rs:initials}}
```

Tested with `"Élodie Ünal"` → `"ÉÜ"` and `"ßtraße"` → `"SS"`.

## 3. Case-insensitive word frequency without needless allocation

```rust,ignore
{{#include ../../examples/beginner/src/solutions.rs:case_insensitive}}
```

A subtlety the test pins down: `HashMap::entry` keeps the key that's already in the map. In
`"The cat saw the CAT"`, the key `the` is owned (first seen as `The`), while `cat` stays borrowed,
because `CAT`'s lowercase copy is only used for the lookup and then dropped.
