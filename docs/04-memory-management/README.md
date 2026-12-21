# Memory Management

## Overview

Rust gives C-level control over where data lives and how it is laid out,
while ownership guarantees that every allocation is freed exactly once.
This chapter covers the stack, the heap and static memory, layout rules
(with **measured** output from this repository), smart pointers and
interior mutability, and cache effects.

Executable companions:
[`experiments/memory-layout`](../../experiments/memory-layout/src/lib.rs) (run it with
`cargo run -p memory-layout`) and
[`examples/intermediate/src/smart_pointers.rs`](../../examples/intermediate/src/smart_pointers.rs).

## Stack, heap and static memory

| | Stack | Heap | Static |
|---|---|---|---|
| Lifetime | Scope of the function frame | Until the owner drops it | Whole program |
| Allocation cost | Bumping the stack pointer (≈ free) | Allocator call (variable) | None at runtime |
| Size known | At compile time (`Sized`) | At runtime | At compile time |
| Examples | `let x: [u8; 64]`, `i32`, the *handle* of a `Vec` | The *contents* of `Vec`, `String`, `Box` | `static`, string literals, vtables |

A `Vec<u8>` is a stack value of three words (pointer, capacity, length,
in an unspecified order) pointing at a heap buffer:

```mermaid
flowchart LR
    subgraph Stack
      V["v: Vec&lt;u8&gt;<br/>ptr | cap = 8 | len = 3"]
      S["s: &amp;[u8]<br/>ptr | len = 2"]
    end
    subgraph Heap
      B["[ 10 | 20 | 30 | _ | _ | _ | _ | _ ]"]
    end
    V --> B
    S -->|"points at v[1..3]"| B
```

## Layout: size, alignment and padding

Every type has a **size** and an **alignment**. Its size is always a
multiple of its alignment, and each field sits at an offset that is a
multiple of the field's alignment. Padding fills the gaps.

```rust,ignore
{{#include ../../experiments/memory-layout/src/lib.rs:padding_types}}
```

### Representations

| `repr` | Field order | Use for | Guarantees |
|---|---|---|---|
| `repr(Rust)` (default) | **Unspecified**; the compiler may reorder fields to cut padding | Everything internal | Almost none: fields don't overlap, and size is a multiple of alignment |
| `repr(C)` | Declaration order, C rules | FFI, memory-mapped hardware, binary formats | Same layout as the equivalent C struct |
| `repr(transparent)` | Same as its single non-zero-sized field | Newtypes crossing FFI, ABI-compatible wrappers | Same layout **and ABI** as the field |
| `repr(u8)` / `repr(i32)` … on enums | Explicit discriminant type | FFI enums, compact tags | Discriminant size |
| `repr(align(N))` | Raises alignment | Avoiding false sharing (cache-line padding) | `align_of == N` (at least) |
| `repr(packed)` | Removes padding | Wire formats (careful) | Taking a reference to a misaligned field is a compile error |

**Never** rely on `repr(Rust)` field order or size for serialization,
FFI, or `transmute`.

### Measured layouts

Output of `cargo run -p memory-layout`, captured on 2026-12-12 with
rustc 1.100.1 on `aarch64-apple-darwin` (64-bit). Rows marked
*impl-detail* are what **this** compiler did on **this** target. They can
change, and the tests in the experiment assert none of them.

| Type | Size | Align | Status |
|---|---:|---:|---|
| `u8` / `bool` | 1 | 1 | guaranteed size |
| `char` | 4 | 4 | guaranteed size |
| `u64` | 8 | 8 | size guaranteed; align is target-dependent (4 on some 32-bit targets) |
| `u128` | 16 | 16 | size guaranteed; align is target-dependent |
| `()` | 0 | 1 | guaranteed (zero-sized type) |
| `&u8`, `Box<u64>` | 8 | 8 | guaranteed pointer-sized |
| `Option<&u8>`, `Option<Box<u64>>` | 8 | 8 | **guaranteed** null-pointer optimization |
| `Option<NonZeroU32>` | 4 | 4 | **guaranteed** niche |
| `Option<u32>` | 8 | 4 | impl-detail (needs a separate tag) |
| `&[u8]`, `&str`, `&dyn Debug` | 16 | 8 | impl-detail: wide pointers are currently two words |
| `String`, `Vec<u8>` | 24 | 8 | impl-detail |
| `Option<String>` | 24 | 8 | impl-detail: a niche in `String` makes `None` free |
| `PaddedC` (u8, u32, u8; `repr(C)`) | 12 | 4 | guaranteed: offsets measured as `[0, 4, 8]` |
| `PaddedRust` (same fields) | 8 | 4 | impl-detail: rustc reordered the fields |
| `ReorderedC` (u32, u8, u8; `repr(C)`) | 8 | 4 | guaranteed |
| `UserId(u64)` `repr(transparent)` | 8 | 8 | guaranteed |
| `enum Message { Quit, Move{x,y: i32}, Write(String) }` | 24 | 8 | impl-detail: the tag is stored in a niche of `String` |
| `RefCell<u8>`, `Mutex<u8>` | 16 | 8 | impl-detail |

Takeaways:

1. **Order `repr(C)` fields from largest to smallest alignment** to
   minimize padding (12 → 8 bytes above). `repr(Rust)` does this for you.
2. **Niches make `Option` free** for references, `Box`, `NonZero*` and
   `NonNull`, and in practice for many std types.
3. Enums are as large as their largest variant plus a tag, unless a niche
   absorbs the tag. Box rarely used large variants to shrink the enum (the
   clippy lint `large_enum_variant` flags these).

### Zero-sized types (ZSTs)

`()`, `PhantomData<T>`, empty structs and uninhabited enums occupy no
memory. `Vec<()>` never allocates, `HashMap<K, ()>` is effectively a set,
and type-state markers cost nothing (tested in
[`typestate.rs`](../../patterns/rust-specific/src/typestate.rs)).

## Smart pointers

| Type | Ownership | Thread-safe | Overhead | Use when |
|---|---|---|---|---|
| `Box<T>` | Unique | if `T` is | 1 pointer; one allocation | Recursive types, large values, trait objects, stable addresses |
| `Rc<T>` | Shared, single thread | No (`!Send`) | Allocation + 2 counters; non-atomic increments | Shared read-only graphs or trees in one thread |
| `Arc<T>` | Shared, multi-thread | Yes if `T: Send + Sync` | Allocation + 2 **atomic** counters | Sharing between threads or tasks |
| `Weak<T>` | Non-owning | Matches `Rc`/`Arc` | Needs `upgrade()` → `Option` | Back-pointers, caches, breaking cycles |
| `Cell<T>` | Interior mutability by copy/replace | No (`!Sync`) | None | Counters and flags inside `&self` methods |
| `RefCell<T>` | Interior mutability, borrow checked at runtime | No | A borrow flag; **panics** on a conflicting borrow | Single-threaded shared mutable state (`Rc<RefCell<T>>`) |
| `Mutex<T>` | Interior mutability, exclusive lock | Yes | OS/futex lock; poisoning | Shared mutable state between threads |
| `RwLock<T>` | Many readers or one writer | Yes | Often costlier than `Mutex` per operation; implementation-dependent | Read-heavy shared state (measure first) |
| `OnceLock<T>` / `LazyLock<T>` | Write once | Yes | One-time sync | Lazy globals ([singleton alternatives](../../patterns/creational/src/singleton.rs)) |
| `Cow<'a, B>` | Borrowed **or** owned | if contents are | An enum tag | Return borrowed data unless modification is needed |
| `Pin<P>` | Promises the pointee won't move | — | None | Self-referential futures; async internals |
| `NonNull<T>` | Raw, non-null, covariant | — | None | Building data structures in `unsafe` code |
| `MaybeUninit<T>` | Possibly uninitialized storage | — | None | Avoiding initialization in performance-critical `unsafe` code |

### Selection guide

```mermaid
flowchart TD
    A["Do you need heap allocation at all?"] -->|"No"| V["Plain value / reference"]
    A -->|"Yes"| B{"How many owners?"}
    B -->|"One"| BOX["Box&lt;T&gt; (or Vec / String)"]
    B -->|"Several"| C{"Across threads?"}
    C -->|"No"| RC["Rc&lt;T&gt;"]
    C -->|"Yes"| ARC["Arc&lt;T&gt;"]
    RC --> D{"Need mutation through shared owners?"}
    ARC --> E{"Need mutation through shared owners?"}
    D -->|"Copy type"| CELL["Rc&lt;Cell&lt;T&gt;&gt;"]
    D -->|"Other"| REFCELL["Rc&lt;RefCell&lt;T&gt;&gt;"]
    E -->|"Integer / bool"| ATOMIC["Arc&lt;AtomicU64&gt; etc."]
    E -->|"Mostly writes or short sections"| MUTEX["Arc&lt;Mutex&lt;T&gt;&gt;"]
    E -->|"Read-heavy, measured"| RW["Arc&lt;RwLock&lt;T&gt;&gt;"]
    B -->|"Parent/child with back-links"| WEAK["Rc/Arc + Weak for the back-link"]
```

Before reaching for `Rc<RefCell<T>>`, check whether a simpler design
works: pass `&mut` explicitly, restructure into a tree that has a single
owner, use indices into a `Vec` (arena-style), or use message passing.
Tested examples of each pointer: `Box` (expression tree), `Rc`/`Weak`
(parent links that cannot leak), `Arc<Mutex>` (counter across threads) and
`Cow` (escape only when needed):

```rust,ignore
{{#include ../../examples/intermediate/src/smart_pointers.rs:rc_weak_tree}}
```

## Memory leaks

Leaking is **safe** in Rust: `Box::leak`, `mem::forget` and `Rc` cycles
all compile without `unsafe`. Safety must never depend on a destructor
running. Typical real leaks: `Rc` cycles (use `Weak` for back-edges),
unbounded caches or queues (bound them), and tasks that never finish.

## Cache locality and false sharing

- A **cache line** is typically 64 bytes on x86-64. The Apple M5 used to
  validate this repository reports `sysctl hw.cachelinesize` = 128. Sequential access to contiguous memory (`Vec<T>`)
  lets the hardware prefetcher work. Pointer chasing (`LinkedList`,
  `Vec<Box<T>>`) defeats it.
- **Struct of arrays** (SoA) beats array of structs (AoS) when a loop reads
  only some of the fields; AoS is usually better when all fields are used
  together. See `docs/10-performance` for an experiment.
- **False sharing.** Two threads writing to different variables on the same
  cache line make that line bounce between cores. Fix it by padding each
  hot per-thread counter to its own line (`#[repr(align(128))]`, or
  `crossbeam_utils::CachePadded`).

## Arena allocation and memory pools

An arena allocates many objects into one big block and frees them all at
once. This suits parsers, compilers and per-request scratch data.
`bumpalo` is the common crate. Index-based arenas (`Vec<Node>` plus
`usize` ids; `slotmap` adds generation counters) are also the standard
answer to graph-shaped ownership.

## Common Mistakes

| Mistake | Fix |
|---|---|
| `Rc<RefCell<T>>` everywhere "to make the borrow checker happy" | Restructure ownership first; see [Ownership](../05-ownership-borrowing/README.md#alternative-designs-when-the-borrow-checker-says-no) |
| `Arc<Mutex<T>>` for read-only shared config | `Arc<T>`: immutable data needs no lock |
| `Vec<Box<T>>` for homogeneous `T` | `Vec<T>`: contiguous storage, one allocation |
| Assuming `size_of::<MyStruct>()` is stable across compilers | Use `repr(C)` and assert sizes in tests where it matters |
| Holding a `RefCell` borrow across a call that borrows again | Limit the borrow's scope; a conflict panics with `BorrowMutError` |

## Official References

- Reference, "Type layout": <https://doc.rust-lang.org/reference/type-layout.html>
- `std::option`, "Representation": <https://doc.rust-lang.org/std/option/index.html#representation>
- `std::mem::size_of` (documented guarantees): <https://doc.rust-lang.org/std/mem/fn.size_of.html>
- The Rustonomicon, "Data Layout": <https://doc.rust-lang.org/nomicon/data.html>
- Rust Book, ch. 15 "Smart Pointers": <https://doc.rust-lang.org/book/ch15-00-smart-pointers.html>
- `std::cell` module docs: <https://doc.rust-lang.org/std/cell/index.html>
