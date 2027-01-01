//! STM32F412RE peripheral description. The exact package marking is a
//! property of the board. The Embassy PAC supplies 97 external vectors.
use super::{
    Architecture, ClockTree, PeripheralMap, Processor, VectorRelocation,
    memory::{Bank, Region},
};

const SRAM_BASE: u32 = 0x2000_0000;

/// STM32F412RE internal memory, clocks and interrupt routing.
pub const STM32F412RE: Processor = Processor {
    family: "STM32F412",
    hal: PeripheralMap::Stm32f412re,
    architecture: Architecture::CortexM4F,
    memory: &[
        Bank::Flash(Region::new(0x0800_0000, 512 * 1024)),
        Bank::Sram(Region::new(SRAM_BASE, 256 * 1024)),
    ],
    startup_sram_base: SRAM_BASE,
    clocks: ClockTree::Stm32f412,
    // RM0402, General-purpose timers (TIM2 to TIM5).
    timers_32bit: &[2, 5],
    vectors: VectorRelocation::Vtor,
    external_irqs: 97,
};

/// DS11139 table 59, VDD 1.7–3.6 V. High-speed SCK and MOSI at 40 pF,
/// with low-speed GPIO control lines at 50 pF. Verify load on the board.
pub const SPI_HIGH: bus_config::SpiPads = bus_config::SpiPads {
    slew: bus_config::SpiSlew::High,
    max_hz: 25_000_000,
    signal_ns: 10,
    control_ns: 100,
};

/// Same control lines, with very-high-speed SCK and MOSI at 30 pF.
pub const SPI_VERY_HIGH: bus_config::SpiPads = bus_config::SpiPads {
    slew: bus_config::SpiSlew::VeryHigh,
    max_hz: 50_000_000,
    signal_ns: 6,
    control_ns: 100,
};
