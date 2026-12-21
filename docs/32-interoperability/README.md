# Interoperability: FFI with C

## Overview

Rust talks to other languages through the **C ABI**: C itself, and C++,
Python, Go, Swift, Java, Node and C# through their C interfaces. This
chapter uses [`examples/ffi`](../../examples/ffi/src/lib.rs), a small C
library ([`csrc/cstats.c`](../../examples/ffi/csrc/cstats.c)) compiled by a
build script with the `cc` crate, plus Rust code that calls it and is
called by it. It has 8 tests.

```text
csrc/cstats.{h,c}  ──cc crate (build.rs)──▶  libcstats.a  ──linked into──▶  ffi-examples
src/sys.rs     raw `unsafe extern "C"` declarations (mirror of the header)
src/safe.rs    safe Rust API: what callers use
src/export.rs  Rust functions exported to C (#[unsafe(no_mangle)] extern "C")
```

**Rule:** keep the raw layer (`sys`) and the safe layer apart. Only the
safe layer is public API in a real crate. The ecosystem convention is a
`foo-sys` crate for the raw bindings and a `foo` crate for the safe API.

## Building and linking C code

```rust,ignore
{{#include ../../examples/ffi/build.rs}}
```

- `cc` finds the platform's C compiler (clang, gcc or MSVC), compiles the files and emits the `cargo:rustc-link-lib` instructions for you.
- `rerun-if-changed` stops the build script from re-running on every build.
- Warnings are turned into errors, so the C half meets the same bar as the Rust half.
- For an already-installed system library, use `pkg-config` or `vcpkg` in the build script instead, and document the system requirement.

## Declaring foreign functions

```rust,ignore
{{#include ../../examples/ffi/src/sys.rs:sys}}
```

| C | Rust |
|---|---|
| `int`, `long`, `char`, `double` | `c_int`, `c_long`, `c_char`, `c_double` (`std::ffi`); their sizes vary by platform |
| `int32_t`, `uint8_t`, `int64_t` | `i32`, `u8`, `i64` |
| `size_t` | `usize` (*guaranteed* the same on all platforms Rust supports) |
| `const T *` / `T *` | `*const T` / `*mut T` |
| Nullable function pointer | `Option<unsafe extern "C" fn(..)>`; the null-pointer optimization is *guaranteed* for `Option<fn>` |
| `bool` (C99) | `bool` (guaranteed to match `_Bool`) |
| `struct` used by value | `#[repr(C)] struct` with fields in the same order |
| Opaque `struct foo;` | Zero-sized `#[repr(C)]` struct with a `PhantomData` marker |
| Enum | `#[repr(C)]` / `#[repr(i32)]` enum **only if C can never send an unknown value**; otherwise use an integer plus constants (an invalid discriminant is UB) |

**Edition 2024** requires `unsafe extern "C" { ... }`. Inside it,
individual functions with no preconditions can be marked `safe fn`
(`cstats_acc_new` above). Declaring a wrong signature is UB that the
compiler can't detect. For anything larger than a few functions, generate
declarations with **bindgen**.

## Strings

```rust,ignore
{{#include ../../examples/ffi/src/safe.rs:strings}}
```

| Type | Owned? | Encoding | NUL-terminated |
|---|---|---|---|
| `String` / `&str` | Owned / borrowed | UTF-8, validated | No; may contain `\0` |
| `CString` / `&CStr` | Owned / borrowed | Bytes, no interior NUL | Yes |
| `c"literal"` | `&'static CStr` (stable since 1.77) | Bytes | Yes |
| `OsString` / `&OsStr` | | Platform-native (paths, environment) | No |

Pitfalls:

- **Interior NUL bytes.** `CString::new("a\0b")` returns an error. Report it; don't truncate silently.
- **Lifetime.** Never write `CString::new(s)?.as_ptr()` as a single expression passed to C. The temporary `CString` is dropped at the end of the statement, which can leave a dangling pointer (rustc 1.100 warns by default: `dangling_pointers_from_temporaries`). Bind the `CString` to a variable first.
- **Encoding from C.** `CStr::to_str` validates UTF-8; `to_string_lossy` replaces invalid bytes.
- **Who frees?** Memory must be freed by the allocator that allocated it. A string `malloc`ed by C needs C's `free` (or a `foo_free_string` function). A `CString` given to C with `into_raw` must come back through `CString::from_raw`.

## Callbacks and panics

```rust,ignore
{{#include ../../examples/ffi/src/safe.rs:callback}}
```

The **trampoline** pattern turns any Rust closure into a C callback. C sees a
plain function pointer plus a `void *` that carries the closure state.

**Panics and the C ABI:**

- Since Rust 1.81, a panic that tries to unwind out of an `extern "C"` function **aborts the process** (it was UB before).
- To let unwinding cross the boundary on purpose, use `extern "C-unwind"`. Only do this when the C side is built to cope with it.
- Usually the best choice is what the trampoline does: `catch_unwind`, pass the failure across the boundary as an ordinary return value, and re-raise the panic on the Rust side (test `panics_in_callbacks_do_not_unwind_through_c`).

## Owning C objects: RAII handles

```rust,ignore
{{#include ../../examples/ffi/src/safe.rs:handle}}
```

- `NonNull` plus a check at construction means NULL is never stored.
- `Drop` calls the C destructor exactly once.
- **Thread safety is opt-in.** Implement `Send` / `Sync` only if the C library documents that it is thread-safe.
- Leak check: `leaks --atExit` (macOS) on the test binary reported **0 leaks**. AddressSanitizer could not be used on this machine: the nightly Rust ASan runtime and Apple clang 21's ASan are incompatible (link error `___asan_version_mismatch_check_apple_clang_2100`). On Linux, build both halves with the same LLVM version, or use valgrind.

## Calling Rust from C

```rust,ignore
{{#include ../../examples/ffi/src/export.rs:export}}
```

- `#[unsafe(no_mangle)]` (edition 2024 syntax) keeps the symbol name `rust_checksum`. It is an unsafe attribute because two functions with the same symbol name are UB at link time.
- Handle `NULL` with `len == 0` explicitly. `slice::from_raw_parts` requires a non-null pointer even for zero length.
- To build a library for other languages, set `crate-type = ["cdylib"]` (shared library) or `["staticlib"]`. Generate the C header with **cbindgen**.
- Test `c_calls_back_into_rust`: Rust → C → Rust round trip.

## Tooling

| Tool | Direction | Use |
|---|---|---|
| `cc` | Build C/C++ sources into the crate | Small vendored C code |
| `bindgen` | C headers → Rust `extern` declarations | Large or changing C APIs (needs libclang) |
| `cbindgen` | Rust → C/C++ header | Shipping a Rust library to C users |
| `cxx` | Safe bidirectional C++ ↔ Rust bridge | C++ codebases: `std::string`, `unique_ptr`, `Vec` across the boundary |
| PyO3 + maturin | Rust ↔ Python | Python extension modules |
| napi-rs | Rust ↔ Node.js | Node addons |
| `jni` | Rust ↔ JVM | Android, Java |
| UniFFI | Rust → Kotlin, Swift, Python | Mobile apps sharing Rust core logic |
| `wasm-bindgen` | Rust ↔ JavaScript (WASM) | Browser; see docs/27 (planned) |

## Checklist for an FFI boundary

- [ ] The raw declarations match the header exactly (or are generated by bindgen); pointer constness and integer widths are checked.
- [ ] Every pointer argument: may it be NULL? Who owns it? How long must it stay valid? Does C keep it after the call?
- [ ] Every allocation is freed by the same allocator that made it.
- [ ] No panic crosses the boundary (`catch_unwind` in callbacks and exported functions).
- [ ] Strings: interior NUL is handled, and UTF-8 validity is decided explicitly.
- [ ] Enums from C are received as integers and converted with `TryFrom`.
- [ ] `Send`/`Sync` follow the C library's documented thread-safety.
- [ ] Tested under ASan / valgrind / `leaks`. Miri can't run foreign code.

## Official References

- The Rustonomicon, "FFI": <https://doc.rust-lang.org/nomicon/ffi.html>
- `std::ffi` module: <https://doc.rust-lang.org/std/ffi/index.html>
- The Rust Reference, "External blocks": <https://doc.rust-lang.org/reference/items/external-blocks.html>
- Edition guide, "Unsafe extern blocks": <https://doc.rust-lang.org/edition-guide/rust-2024/unsafe-extern.html>
- `cc` crate: <https://docs.rs/cc>
- bindgen user guide: <https://rust-lang.github.io/rust-bindgen/>
- cbindgen: <https://github.com/mozilla/cbindgen>
- cxx: <https://cxx.rs/>
- PyO3 user guide: <https://pyo3.rs/>
