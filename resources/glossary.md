# Glossary

| Term | Definition | See |
|---|---|---|
| **ABI** | Binary calling convention and data layout. Rust's own ABI is unstable; use `extern "C"` across library boundaries. | [Runtime](../docs/02-language-internals/runtime-behavior.md) |
| **Alignment** | The required address multiple for a type; `size_of` is always a multiple of `align_of`. | [Memory](../docs/04-memory-management/README.md) |
| **Borrow** | A reference (`&T` or `&mut T`) that grants access without ownership. | [Ownership](../docs/05-ownership-borrowing/README.md) |
| **Borrow checker** | The rustc analysis (on MIR) that enforces the borrowing rules. | [Pipeline](../docs/02-language-internals/compilation-pipeline.md) |
| **Coherence / orphan rule** | You may implement a trait for a type only if one of the two is local to your crate. | [Type system](../docs/03-type-system/README.md) |
| **Crate** | A compilation unit: a library or a binary. | [Fundamentals](../docs/01-rust-fundamentals/README.md) |
| **Drop** | The destructor trait; it runs when the owner goes out of scope. | [Runtime](../docs/02-language-internals/runtime-behavior.md) |
| **DST** | Dynamically sized type (`str`, `[T]`, `dyn Trait`); always used behind a pointer. | [Type system](../docs/03-type-system/README.md) |
| **Dyn compatibility** | Whether a trait can be used as `dyn Trait` (formerly "object safety"). | [Type system](../docs/03-type-system/README.md) |
| **Edition** | An opt-in language version (2015/2018/2021/2024); crates of different editions interoperate. | [Intro](../docs/00-introduction/README.md) |
| **HIR / THIR / MIR** | rustc's intermediate representations (implementation details). | [Pipeline](../docs/02-language-internals/compilation-pipeline.md) |
| **Interior mutability** | Mutating through `&T` via `Cell`, `RefCell`, `Mutex` or atomics (built on `UnsafeCell`). | [Memory](../docs/04-memory-management/README.md) |
| **Lifetime** | A compile-time region during which a reference must be valid. | [Ownership](../docs/05-ownership-borrowing/README.md) |
| **Monomorphization** | Generating a separate copy of generic code for each concrete type. | [Pipeline](../docs/02-language-internals/compilation-pipeline.md) |
| **Move** | A transfer of ownership; the source becomes unusable. | [Ownership](../docs/05-ownership-borrowing/README.md) |
| **MSRV** | Minimum supported Rust version (`rust-version` in Cargo.toml). | |
| **Niche** | Invalid bit patterns of a type (null for references, 0 for `NonZero*`) that enums use to store their tag for free. | [Memory](../docs/04-memory-management/README.md#measured-layouts) |
| **NLL** | Non-lexical lifetimes: borrows end at their last use. | [Ownership](../docs/05-ownership-borrowing/README.md) |
| **Pin** | A wrapper promising that the pointee won't move; needed for self-referential futures. | |
| **RAII** | Resource Acquisition Is Initialization: resources are freed by destructors. | [RAII guard](../patterns/rust-specific/src/raii_guard.rs) |
| **`Send` / `Sync`** | Auto traits: safe to move to another thread / safe to share `&T` between threads. | [Strengths](../docs/00-introduction/strengths.md) |
| **Soundness** | A safe API is sound if no safe usage can cause undefined behaviour. | |
| **Type-state** | Encoding an object's state in its type so invalid operations don't compile. | [typestate.rs](../patterns/rust-specific/src/typestate.rs) |
| **UB (undefined behaviour)** | Behaviour the compiler assumes never happens, such as data races or invalid values; only reachable through `unsafe`. | Reference: "Behavior considered undefined" |
| **Variance** | Rules for when `F<'long>` may stand in for `F<'short>` (covariant, contravariant, invariant). | [Type system](../docs/03-type-system/README.md) |
| **Wide (fat) pointer** | A pointer plus metadata (length or vtable) for DSTs. | [Memory](../docs/04-memory-management/README.md) |
| **ZST** | Zero-sized type: `()`, `PhantomData`, empty structs. | [Memory](../docs/04-memory-management/README.md) |
