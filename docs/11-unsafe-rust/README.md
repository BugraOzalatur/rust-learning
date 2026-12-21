# Unsafe Rust

## Overview

`unsafe` does not turn off the borrow checker or type checking. It unlocks
exactly five extra operations. In exchange, **you** must prove the
invariants that the compiler can no longer check. The goal is never "unsafe
code"; it is a **safe abstraction** whose small unsafe core has been
checked as carefully as possible.

Code: [`examples/unsafe-rust`](../../examples/unsafe-rust/src/lib.rs). It has
13 tests, all of which also pass under **Miri**.

## The five superpowers

Inside an `unsafe` block or `unsafe fn` you may:

1. Dereference a raw pointer (`*const T`, `*mut T`).
2. Call an `unsafe fn` (including FFI functions).
3. Access or modify a `static mut`. Avoid this; prefer atomics, `Mutex` or `OnceLock`.
4. Implement an `unsafe trait` (`Send`, `Sync`, `GlobalAlloc`).
5. Access fields of a `union`.

Everything else (borrow rules for references, type checking, bounds checks
on `v[i]`) still applies.

## Undefined behavior

*Guarantee:* safe Rust cannot cause undefined behavior (UB), as long as the
unsafe code it calls is sound. UB is not "a crash". The optimizer assumes
UB never happens, so a program with UB can do *anything*, including appear
to work until a compiler upgrade. A partial list of UB (see the Reference
for the full one):

- Dereferencing a dangling, null or misaligned pointer; reading out of bounds.
- Breaking aliasing rules: a `&mut T` that coexists with any other usable reference to the same data, or mutation through a `&T` without `UnsafeCell`.
- Producing an invalid value: a `bool` other than 0/1, an invalid `char`, a null reference, an enum with an invalid discriminant, uninitialized memory read as an integer.
- Data races.
- Unwinding out of a function with the `"C"` ABI (use `"C-unwind"` where unwinding is intended).

## Soundness: the actual goal

> A safe function is **sound** if no safe caller can use it to cause UB,
> whatever arguments they pass.

The checklist used for every unsafe block in this repository:

1. **State the invariants** of the type, as numbered items in its doc comment (see `MiniVec`'s I1–I4).
2. **Validate before trusting.** Put asserts that unsafe code relies on *before* the unsafe block (`split_at_mut` asserts `mid <= len` first).
3. **Write a `// SAFETY:` comment** that argues why each precondition of each unsafe operation holds. Clippy enforces its presence (`undocumented_unsafe_blocks` is set to warn in the workspace lints, and CI runs with `-D warnings`).
4. **Document `# Safety`** on every `unsafe fn`: what the caller must guarantee.
5. **Keep the unsafe region small.** Encapsulate it in a module whose public API is safe, and keep invariant-carrying fields private.
6. **Think about panics.** Can a panic (from user code such as `Clone`, `Drop` or a closure) leave the invariants broken? See `array_from_fn`.
7. **Test, including edge cases:** empty inputs, zero-sized types, panics in callbacks, `Send`/`Sync`.
8. **Run Miri** (below).

This workspace sets `unsafe_code = "deny"`. Each module that needs unsafe
opts out on its own with `#[allow(unsafe_code)]` and a comment, so a single
`grep -rn "allow(unsafe_code)"` lists the entire unsafe surface.

## Example 1: splitting a slice

```rust,ignore
{{#include ../../examples/unsafe-rust/src/split.rs:split_at_mut}}
```

The borrow checker reasons about *places*, not index ranges, so it can't
see that `[0, mid)` and `[mid, len)` are disjoint. The comment proves it.
Get `mid` wrong by one and two `&mut` overlap. That is UB even if nothing
visibly goes wrong; see the Miri section.

## Example 2: a minimal `Vec`

```rust,ignore
{{#include ../../examples/unsafe-rust/src/mini_vec.rs:struct}}
```
```rust,ignore
{{#include ../../examples/unsafe-rust/src/mini_vec.rs:grow}}
```
```rust,ignore
{{#include ../../examples/unsafe-rust/src/mini_vec.rs:push_pop}}
```
```rust,ignore
{{#include ../../examples/unsafe-rust/src/mini_vec.rs:drop}}
```

Points worth noticing:

- **`PhantomData<T>`** tells the drop checker that `MiniVec<T>` owns `T`s.
- **`unsafe impl Send/Sync`.** The raw `NonNull` makes the type `!Send` and `!Sync` by default; we restore the same bounds `Vec` has. Getting these wrong is one of the most common soundness bugs.
- **Zero-sized types** need their own case. You must never allocate zero bytes, so ZSTs get a dangling pointer and "infinite" capacity.
- **Order matters in `pop`:** decrement `len` *before* moving the value out, so the element can never be dropped twice.
- `Layout::array` checks for overflow, including the allocator's `isize::MAX` limit.

## Example 3: `MaybeUninit` and panic safety

```rust,ignore
{{#include ../../examples/unsafe-rust/src/uninit.rs:array_from_fn}}
```

`panic_drops_only_initialized_elements` makes the closure panic at index 3
and checks with `Rc::strong_count` that exactly the 3 initialized elements
were dropped: no leak, no double drop, and no drop of garbage.
`std::mem::uninitialized()` is deprecated precisely because it can't
express this correctly; use `MaybeUninit`.

## Example 4: a counting global allocator

```rust,ignore
{{#include ../../examples/unsafe-rust/src/counting_alloc.rs:counting}}
```

Implementing `GlobalAlloc` requires `unsafe impl`, because the compiler
trusts the allocator completely. Forwarding to `System` is the simplest
sound design. The bookkeeping must not allocate (that would recurse) and
must not panic. Results are in [Heap allocations, counted](../04-memory-management/allocations.md).

## Miri

Miri is an interpreter for Rust's mid-level IR that checks for UB as it
runs: out-of-bounds access, use after free, invalid values, data races, and
aliasing violations under the Stacked Borrows (default) or Tree Borrows
models.

```bash
rustup toolchain install nightly --component miri   # once
cargo +nightly miri test -p unsafe-rust             # 13 passed, no UB reported
```

**Does it actually catch bugs?** Three deliberately broken functions were
checked in a scratch crate (not part of the repository) with
nightly-2026-12-11:

| Bug | Normal `cargo test` | `cargo miri test` |
|---|---|---|
| `split_at_mut` off by one (two overlapping `&mut`) | **passes** | `Undefined Behavior: trying to retag ... for Unique permission ..., but that tag does not exist in the borrow stack` |
| Read through a pointer after `drop(Box)` | failed here (memory reused); could equally pass | `memory access failed: ... has been freed, so this pointer is dangling` |
| Read 1 byte past the end of a `[u8; 2]` | **passes** | `memory access failed: ... at or beyond the end of the allocation of size 2 bytes` |

Two of the three bugs pass ordinary tests. That is the whole argument for
Miri.

Limits of Miri:

- It only checks code paths your tests execute.
- It is roughly 100× or more slower than native.
- It can't run most FFI, inline assembly or platform syscalls.
- Its aliasing models are *proposals*, not the final official Rust rules.

Complementary tools: AddressSanitizer and ThreadSanitizer
(`-Zsanitizer=...`, nightly), fuzzing (`cargo fuzz`), and Loom for atomics
([concurrency chapter](../08-concurrency/README.md)).

## When to use unsafe

| Situation | Use unsafe? |
|---|---|
| "The borrow checker won't let me" | **No.** Restructure (see [ownership](../05-ownership-borrowing/README.md)), use indices, `split_at_mut`, `mem::take`, `Cell`/`RefCell` |
| Performance: removing bounds checks | Rarely. Measure first; iterators and `chunks_exact` usually remove the checks safely. Then `get_unchecked` with a proof |
| FFI | Yes, unavoidably. Wrap it in a safe API |
| Implementing a new data structure (intrusive lists, arenas, lock-free) | Possibly. First check crates.io for an audited implementation |
| Hardware, embedded registers, allocators | Yes |
| Transmuting between types | Prefer `from_ne_bytes`, `bytemuck` or `zerocopy`, which check layout requirements at compile time |

## Common Mistakes

| Mistake | Fix |
|---|---|
| Creating a `&mut` to data that something else can still read | Work with raw pointers throughout, and create references only for the exact region and duration needed |
| `unsafe impl Send` "to make it compile" | Argue *why* the type is thread-safe, or don't implement it |
| Reading uninitialized memory as an integer (`mem::uninitialized`, `set_len` before writing) | `MaybeUninit`; write first, then `set_len` |
| `Vec::from_raw_parts` with the wrong capacity or allocator | Use only parts that came from `Vec::into_raw_parts` (or `ManuallyDrop` + `as_mut_ptr`) |
| `static mut` | Atomics, `Mutex`, `OnceLock`, `LazyLock`. Since edition 2024, references to `static mut` are a hard error by default (`static_mut_refs` lint) |
| Unsafe code trusting a safe trait's behaviour (`Ord`, `Hash`, `Iterator::size_hint`) | Safe trait implementations may be wrong or malicious. Unsafe code must stay sound anyway (e.g. `size_hint` is only a hint) |
| `#[no_mangle]` / `extern "C"` blocks in edition 2024 | Write `#[unsafe(no_mangle)]` and `unsafe extern "C" { ... }` |

## Official References

- The Rust Reference, "Behavior considered undefined": <https://doc.rust-lang.org/reference/behavior-considered-undefined.html>
- The Rustonomicon: <https://doc.rust-lang.org/nomicon/> (the `Vec` chapter is the model for `MiniVec`)
- `std::mem::MaybeUninit`: <https://doc.rust-lang.org/std/mem/union.MaybeUninit.html>
- `std::alloc::GlobalAlloc`: <https://doc.rust-lang.org/std/alloc/trait.GlobalAlloc.html>
- Miri: <https://github.com/rust-lang/miri>
- Edition guide, "Unsafe extern blocks" and "Unsafe attributes": <https://doc.rust-lang.org/edition-guide/rust-2024/index.html>
- Clippy `undocumented_unsafe_blocks`: <https://rust-lang.github.io/rust-clippy/master/index.html#undocumented_unsafe_blocks>
