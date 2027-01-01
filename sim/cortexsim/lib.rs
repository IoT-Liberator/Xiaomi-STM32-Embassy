//! Application scenarios in tests/, register replay in examples/check_elf.rs
//! and loader tests in ../stock-bootloader/ share a pinned CortexSim revision.

use cortexsim_core::cpu::Memory;
pub mod assembly;
pub mod clock_trial;
/// Appliance models in components/ alongside the reusable CortexSim devices.
#[path = "components/mod.rs"]
pub mod devices;
#[path = "hosts/miio.rs"]
pub mod miio;
pub mod runner;
pub mod wiring_reference;
pub use cortexsim_host::{cosim, defmt, elf};

/// Inspect the first response to the pending command. The simulator's results
/// collection omits errors, which must not be hidden by a later success.
pub fn command_reply(lines: &[(u64, String)]) -> Option<&str> {
    lines.iter().map(|(_, text)| text.as_str()).find(|line| {
        let verb = line.split_ascii_whitespace().next();
        matches!(verb, Some("result" | "error"))
    })
}

/// Radio identities observed on the three segmented panels. Shared by the
/// public transfer tests and the private comparisons, independent of board maps.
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

/// CRC-32 as the packed files have it.
pub fn crc32(data: &[u8]) -> u32 {
    data.iter().fold(0, |crc, byte| {
        (0..8).fold(crc ^ u32::from(*byte), |c, _| {
            (c >> 1) ^ ((c & 1) * 0xEDB8_8320)
        })
    })
}
