//! Flash-controller operations shared by the update paths. The loader
//! protocols choose erase units, programming widths and completion waits.
use embassy_stm32::pac::FLASH;

/// Write the controller's unlock sequence. The 3H slot path does this
/// after clearing errors. Other paths first inspect the lock bit.
pub(super) fn write_unlock_keys() {
    FLASH.keyr().write_value(0x4567_0123);
    FLASH.keyr().write_value(0xCDEF_89AB);
}

#[cfg(feature = "backup-registers")]
pub(super) fn unlock_if_locked() {
    if FLASH.cr().read().lock() {
        write_unlock_keys();
    }
}

/// The STM32F412 reports the same programming faults for bytes and words.
#[cfg(any(feature = "mb3", feature = "meb1"))]
pub(super) fn succeeded(sr: embassy_stm32::pac::flash::regs::Sr) -> bool {
    !(sr.operr() || sr.wrperr() || sr.pgaerr() || sr.pgperr() || sr.pgserr())
}
