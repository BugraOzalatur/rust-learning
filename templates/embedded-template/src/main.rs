//! Firmware entry point. Bare-metal only: on other targets this file builds a stub so that
//! `cargo test` / `cargo clippy` work on the development machine.
#![cfg_attr(target_os = "none", no_std, no_main)]

#[cfg(target_os = "none")]
mod firmware {
    use cortex_m::peripheral::{Peripherals, syst::SystClkSource};
    use cortex_m_rt::entry;
    use my_firmware::{Debouncer, Edge};
    use panic_halt as _; // on panic: halt (use `panic-probe` + defmt for debugging output)

    /// Core clock after reset. STM32F411 runs from the 16 MHz HSI by default.
    const CORE_HZ: u32 = 16_000_000;

    #[entry]
    fn main() -> ! {
        // `take` returns `Some` exactly once: singleton ownership of the hardware.
        let Some(mut cp) = Peripherals::take() else {
            panic!("core peripherals already taken");
        };
        // SysTick at 1 kHz: the sampling tick for the debouncer.
        cp.SYST.set_clock_source(SystClkSource::Core);
        cp.SYST.set_reload(CORE_HZ / 1_000 - 1);
        cp.SYST.clear_current();
        cp.SYST.enable_counter();

        let mut button = Debouncer::new(10);
        let mut presses: u32 = 0;
        loop {
            while !cp.SYST.has_wrapped() {}
            // Replace with a real GPIO read from your chip's HAL / PAC crate.
            let raw = read_button();
            if button.update(raw) == Some(Edge::Pressed) {
                presses = presses.wrapping_add(1);
                core::hint::black_box(presses); // stand-in for "toggle an LED"
            }
        }
    }

    /// Placeholder input. A HAL would provide e.g. `pin.is_low()`.
    fn read_button() -> bool {
        false
    }
}

#[cfg(not(target_os = "none"))]
fn main() {
    eprintln!(
        "firmware binary: build with `cargo fw` (thumbv7em-none-eabihf); host builds only run tests"
    );
}
