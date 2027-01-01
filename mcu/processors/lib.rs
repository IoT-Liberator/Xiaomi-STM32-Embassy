//! Processor resources used by the build and startup code.
//! A processor describes an address space and an instruction set. A board
//! records the evidence for the fitted part. The peripheral access library
//! can target a compatible device with a different name.
#![no_std]
#![forbid(unsafe_code)]

use bus_config::ClockTree;
pub mod gd32f30x;
pub mod memory;
pub mod resources;
pub mod stm32f030;
pub mod stm32f412;

/// Instruction set and floating point ABI of the firmware.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Architecture {
    /// ARMv6-M without a floating-point unit.
    CortexM0,
    /// ARMv7E-M with hardware floating point.
    CortexM4F,
}

impl Architecture {
    /// Rust target independent of application or display.
    pub const fn target(self) -> &'static str {
        match self {
            Self::CortexM0 => "thumbv6m-none-eabi",
            Self::CortexM4F => "thumbv7em-none-eabihf",
        }
    }
}

/// How exception handlers become active after startup.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VectorRelocation {
    /// Select a naturally aligned table through the vector table offset register.
    Vtor,
    /// Copy the table to the beginning of SRAM and alias SRAM at zero.
    SramRemap {
        /// SRAM address aliased at zero by the processor.
        base: u32,
    },
}

/// Register definitions used by the board adapter. A compatible register
/// map does not determine the CPU architecture or its clock tree.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PeripheralMap {
    /// Direct peripheral access for the Cortex-M0 build.
    Stm32f030c8,
    /// Embassy STM32F103RC PAC.
    Stm32f103rc,
    /// Embassy STM32F103RE PAC.
    Stm32f103re,
    /// Embassy STM32F412RE PAC.
    Stm32f412re,
}

impl core::fmt::Display for PeripheralMap {
    fn fmt(&self, out: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        out.write_str(match self {
            Self::Stm32f030c8 => "STM32F030C8",
            Self::Stm32f103rc => "STM32F103RC",
            Self::Stm32f103re => "STM32F103RE",
            Self::Stm32f412re => "STM32F412RE",
        })
    }
}

/// Build and startup contract for a compatible processor. Pin multiplexing,
/// DMA requests and register definitions remain with the selected PAC or
/// the peripheral drivers on targets without a PAC.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Processor {
    /// Silicon family, independent of the peripheral description.
    pub family: &'static str,
    /// Compatible peripheral description used by the firmware build.
    pub hal: PeripheralMap,
    /// Instruction set used to compile and link the program.
    pub architecture: Architecture,
    /// Memory banks visible to the linker. The loader owns partitioning.
    pub memory: &'static [memory::Bank],
    /// Address of the bank selected for the initial stack in this profile.
    pub startup_sram_base: u32,
    /// Permitted clock sources, multipliers and bus limits.
    pub clocks: ClockTree,
    /// General-purpose timer instances with 32-bit auto-reload counters.
    pub timers_32bit: &'static [u8],
    /// Exception routing mechanism.
    pub vectors: VectorRelocation,
    /// Number of external entries in the selected interrupt table, holes included.
    pub external_irqs: u32,
}

impl Processor {
    /// Whether the selected general-purpose timer accepts a 32-bit reload value.
    pub const fn has_32bit_timer(&self, timer: u8) -> bool {
        let mut i = 0;
        while i < self.timers_32bit.len() {
            if self.timers_32bit[i] == timer {
                return true;
            }
            i += 1;
        }
        false
    }

    /// Arm exception vectors occupy sixteen words before the peripheral IRQs.
    pub const fn vector_bytes(&self) -> u32 {
        (16 + self.external_irqs) * 4
    }
}
