//! Cortex-M4F builds using STM32F103 peripheral descriptions. These are
//! the linked memory limits and IRQ table of each compatibility profile.
//! They do not assert the fitted chip or unused physical flash capacity.
use super::{
    Architecture, ClockTree, PeripheralMap, Processor, VectorRelocation,
    memory::{Bank, Region},
};

const SRAM_BASE: u32 = 0x2000_0000;

/// GD32F30x using the RC peripheral and memory profile.
pub const GD32F30X_RC: Processor = gd32(
    PeripheralMap::Stm32f103rc,
    &[
        Bank::Flash(Region::new(0x0800_0000, 256 * 1024)),
        Bank::Sram(Region::new(SRAM_BASE, 48 * 1024)),
    ],
);

/// GD32F30x using the RE peripheral and memory profile.
pub const GD32F30X_RE: Processor = gd32(
    PeripheralMap::Stm32f103re,
    &[
        Bank::Flash(Region::new(0x0800_0000, 512 * 1024)),
        Bank::Sram(Region::new(SRAM_BASE, 64 * 1024)),
    ],
);

const fn gd32(hal: PeripheralMap, memory: &'static [Bank]) -> Processor {
    Processor {
        family: "GD32F30x",
        hal,
        architecture: Architecture::CortexM4F,
        memory,
        startup_sram_base: SRAM_BASE,
        clocks: ClockTree::Gd32f30x,
        // GD32F303xx datasheet Rev 3.2, General-purpose timers.
        timers_32bit: &[],
        vectors: VectorRelocation::Vtor,
        external_irqs: 60,
    }
}

/// GD32F303xx Rev 3.2 table 4-24, VDD 2.6–3.6 V, 50 pF at 25 °C.
/// The 2 MHz drive allows edges up to 56 ns. Keep it on CS and D/C,
/// with the 10 MHz drive on SCK and MOSI. Verify load on the board.
pub const SPI_10MHZ: bus_config::SpiPads = bus_config::SpiPads {
    slew: bus_config::SpiSlew::Medium,
    max_hz: 10_000_000,
    signal_ns: 6,
    control_ns: 56,
};
