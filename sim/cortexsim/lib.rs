//! Application scenarios in tests/, register replay in examples/check_elf.rs
//! and loader tests in ../stock-bootloader/ share a pinned CortexSim revision.

/// Supply the F0 simulator-only ELF's startup marker in reserved SRAM.
/// A transfer containing the manufacturer's firmware must enter unmodified.
pub fn enable_f0_simulation(mcu: &mut cortexsim_core::mcu::Mcu) {
    use cortexsim_core::{chip::Family, cpu::Memory};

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
