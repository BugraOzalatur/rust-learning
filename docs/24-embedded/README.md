# Embedded Systems

## Why Rust on microcontrollers

`no_std` Rust gives memory safety without an allocator or OS, zero-cost abstractions for
registers (typed peripheral access crates), and `embedded-hal` traits that make drivers portable
across chips. Ownership of peripherals is enforced by the type system: two parts of the code can't
both own the same pin.

## Ecosystem

Versions from `cargo info` on 2026-12-13; *used here* means compiled and tested in this repository, otherwise listed for orientation only.

| Crate / tool | Version | Role | Status |
|---|---|---|---|
| `cortex-m`, `cortex-m-rt` | 0.7.10, 0.7.7 | Core peripherals, startup and vector table for Arm Cortex-M | *used here* (template, built) |
| `panic-halt` | 1.0.0 | Panic handler for `no_std` | *used here* |
| `embedded-hal` | 1.0.0 | Portable driver traits (GPIO, SPI, I²C, delays) | orientation |
| `embassy-executor` (+ embassy HALs) | 0.10.0 | Async executor for microcontrollers; interrupt-driven, no heap | orientation |
| `rtic` | 2.4.0 | Real-time interrupt-driven concurrency with compile-time priority analysis | orientation |
| `probe-rs` | tool | Flashing, debugging, `defmt` logging over a debug probe | orientation |

## The template

[`templates/embedded-template`](../../templates/embedded-template) builds for
`thumbv7em-none-eabihf` (Cortex-M4F/M7F). The design: **all logic in a `no_std` library that is
unit-tested on the host**, with a thin `main.rs` that wires it to hardware. `memory.x` declares
flash and RAM; `build.rs` passes it to the linker. Verified: the ELF builds and the vector table
sits at the flash origin. **Not run on hardware.**

## Engineering rules

1. Test logic on the host (`cargo test` on the development machine); keep hardware access thin.
2. No heap by default. Use fixed-capacity collections (`heapless`) and static allocation.
3. Interrupts and shared state: critical sections (`critical-section` crate) or RTIC/Embassy
   instead of `static mut`.
4. Size and speed: `opt-level = "s"` or `"z"`, LTO, `panic = "abort"`; check with `cargo size`.
5. Use `defmt` for logging: formatting happens on the host, not in flash.
6. Watchdogs and brown-out handling are part of the design, not an afterthought.
