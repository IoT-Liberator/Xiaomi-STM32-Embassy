//! Flash-controller operations shared by the update paths. The loader
//! protocols choose erase units, programming widths and completion waits.
use embassy_stm32::pac::FLASH;

/// Write the controller's unlock sequence. The 3H slot path does this
/// after clearing errors. Other paths first inspect the lock bit.
pub(super) fn write_unlock_keys() {
    FLASH.keyr().write_value(0x4567_0123);
    FLASH.keyr().write_value(0xCDEF_89AB);
}

#[cfg(any(update_receiver = "application", update_receiver = "page_mark"))]
pub(super) fn unlock_if_locked() {
    if FLASH.cr().read().lock() {
        write_unlock_keys();
    }
}

/// The STM32F412 reports the same programming faults for bytes and words.
#[cfg(stm32f4)]
pub(super) fn succeeded(sr: embassy_stm32::pac::flash::regs::Sr) -> bool {
    !(sr.operr() || sr.wrperr() || sr.pgaerr() || sr.pgperr() || sr.pgserr())
}

/// Resolve a loader-owned erase range through the selected chip's HAL
/// geometry. Compile only complete sectors in bank one. An address inside
/// a sector must never enlarge an erase to cover adjacent storage.
#[cfg(stm32f4)]
pub(super) const fn sectors<const N: usize>(area: purifier_profiles::memory::Region) -> [u8; N] {
    use embassy_stm32::flash::{FLASH_BASE, FLASH_REGIONS, FlashBank};
    let mut sectors = [0; N];
    let mut count = 0;
    let mut number = 0;
    let mut region = 0;
    let mut cursor = area.start;
    while region < FLASH_REGIONS.len() {
        let bank = FLASH_REGIONS[region];
        if matches!(bank.bank, FlashBank::Bank1) {
            let mut offset = 0;
            while offset < bank.size {
                let start = FLASH_BASE as u32 + bank.offset + offset;
                if cursor == start && cursor < area.end() {
                    assert!(count < N, "erase range needs more sectors");
                    sectors[count] = number;
                    count += 1;
                    cursor += bank.erase_size;
                }
                number += 1;
                offset += bank.erase_size;
            }
        }
        region += 1;
    }
    assert!(
        count == N && cursor == area.end(),
        "erase range must span complete sectors"
    );
    sectors
}
