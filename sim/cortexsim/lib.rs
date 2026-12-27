//! Application scenarios in tests/, register replay in examples/check_elf.rs
//! and loader tests in ../stock-bootloader/ share a pinned CortexSim revision.

use cortexsim_core::cpu::Memory;

/// Supply the STM32F0 simulator-only ELF's startup marker in reserved SRAM.
/// A transfer containing the manufacturer's firmware must enter unmodified.
pub fn seed_segment_panel_marker(mcu: &mut cortexsim_core::mcu::Mcu) {
    use cortexsim_core::chip::Family;

    assert_eq!(mcu.chip.family, Family::Stm32F0);
    mcu.mem.write32(0x2000_0000, 0x5349_4d30);
}

/// Inspect the first response to the pending command. The simulator's results
/// collection omits errors, which must not be hidden by a later success.
pub fn command_reply(lines: &[(u64, String)]) -> Option<&str> {
    lines.iter().map(|(_, text)| text.as_str()).find(|line| {
        let verb = line.split_ascii_whitespace().next();
        matches!(verb, Some("result" | "error"))
    })
}

/// Radio identities observed on the three segmented panels. Shared by the
/// public ELF tests and the private comparisons, independent of board maps.
pub fn segmented_model(id: &str) -> Option<&'static str> {
    match id {
        "mb4" => Some("zhimi.airpurifier.mb4"),
        "mb4a" => Some("zhimi.airp.mb4a"),
        "rmb1" => Some("zhimi.airp.rmb1"),
        _ => None,
    }
}

/// Compare all flash outside the ranges the protocol can erase. Report only
/// the first changed address so an assertion never dumps an application.
pub struct FlashSnapshot {
    base: u32,
    bytes: Vec<u8>,
}

impl FlashSnapshot {
    pub fn capture(mcu: &cortexsim_core::mcu::Mcu) -> Self {
        let base = mcu.chip.flash_base;
        let bytes = (base..base + mcu.chip.flash_size)
            .map(|at| mcu.mem.read8_raw(at))
            .collect();
        Self { base, bytes }
    }

    pub fn check(&self, mcu: &cortexsim_core::mcu::Mcu, allowed: &[std::ops::Range<u32>]) {
        for (offset, &byte) in self.bytes.iter().enumerate() {
            let at = self.base + offset as u32;
            if byte != mcu.mem.read8_raw(at) {
                assert!(
                    allowed.iter().any(|area| area.contains(&at)),
                    "unexpected flash change at {at:#x}"
                );
            }
        }
    }
}
