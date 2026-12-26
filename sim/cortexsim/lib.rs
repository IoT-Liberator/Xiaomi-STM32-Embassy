//! Application scenarios in tests/, register replay in examples/check_elf.rs
//! and loader tests in ../stock-bootloader/ share a pinned CortexSim revision.

/// Supply the F0 simulator-only ELF's startup marker in reserved SRAM.
/// A transfer containing the manufacturer's firmware must enter unmodified.
pub fn enable_f0_simulation(mcu: &mut cortexsim_core::mcu::Mcu) {
    use cortexsim_core::{chip::Family, cpu::Memory};

    assert_eq!(mcu.chip.family, Family::Stm32F0);
    mcu.mem.write32(0x2000_0000, 0x5349_4d30);
}
