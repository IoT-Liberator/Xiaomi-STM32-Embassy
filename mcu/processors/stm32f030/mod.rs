//! STM32F030C8 address space used to test the Cortex-M0 applications.
//! This describes the build model. Neither a package marking nor an
//! installer partition can be inferred from the size of an observed file.
use super::{
    Architecture, ClockTree, PeripheralMap, Processor, VectorRelocation,
    memory::{Bank, Region},
};

const SRAM_BASE: u32 = 0x2000_0000;

/// STM32F030C8 with SRAM remapping and 32 external interrupt table entries.
pub const STM32F030C8: Processor = Processor {
    family: "STM32F030",
    hal: PeripheralMap::Stm32f030c8,
    architecture: Architecture::CortexM0,
    memory: &[
        Bank::Flash(Region::new(0x0800_0000, 64 * 1024)),
        Bank::Sram(Region::new(SRAM_BASE, 8 * 1024)),
    ],
    startup_sram_base: SRAM_BASE,
    clocks: ClockTree::Stm32f030,
    timers_32bit: &[],
    vectors: VectorRelocation::SramRemap { base: SRAM_BASE },
    external_irqs: 32,
};
