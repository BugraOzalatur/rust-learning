# my-firmware (embedded template)

Cortex-M4F (`thumbv7em-none-eabihf`), `no_std`, built on `cortex-m-rt`. Example memory map:
STM32F411. **Edit `memory.x` and `CORE_HZ` for your chip.**

```bash
cp -r templates/embedded-template ../my-firmware && cd ../my-firmware
rustup target add thumbv7em-none-eabihf
cargo test        # hardware-independent logic, on your machine
cargo fw          # alias: build --release --target thumbv7em-none-eabihf
# flash/run on hardware (needs a debug probe): cargo install probe-rs-tools, then set `runner`
```

| Item | Why |
|---|---|
| `src/lib.rs` is `#![no_std]` with no HAL types | Logic (debouncing, fixed-point filtering) is unit-tested on the host |
| `src/main.rs` builds a stub off-target | `cargo test`/`clippy` work without cross-compiling |
| Target-specific `[dependencies]` | `cortex-m*` only built for `target_os = "none"` |
| `memory.x` + `build.rs` + `-Tlink.x` | The standard cortex-m-rt linking setup |
| `Peripherals::take()` | Ownership of hardware singletons, enforced at runtime once |
| Fixed-point `Ema` | No floating point needed (works on M0 parts without an FPU) |
| `panic-halt` | Smallest panic handler; switch to `defmt` + `panic-probe` for debugging |

Next steps: add your chip's HAL (e.g. `stm32f4xx-hal`, `nrf52840-hal`, `rp2040-hal`) or a
framework such as Embassy (async) or RTIC. See `docs/24-embedded-systems` in the handbook.
This template is **build-verified only**; it has not been run on hardware.
