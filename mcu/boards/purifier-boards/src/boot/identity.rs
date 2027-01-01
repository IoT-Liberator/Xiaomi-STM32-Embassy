//! Reset reason, chip identity and running-image metadata reported to the host.

use crate::board::ACTIVE_TARGET;

/// The reset entry and runtime diagnostics interpret the same board flags.
pub(super) const BOOT: purifier_profiles::boot::Boot = ACTIVE_TARGET
    .boot()
    .expect("selected product has no handoff");
/// A stalled application is reset by the independent watchdog.
pub(super) use purifier_profiles::boot::WATCHDOG_RESET;

/// Why the controller started, in MIIO 15:6 numbers. Call once per start.
#[must_use]
pub fn take_reset_cause() -> u8 {
    // Reset entry snapshots the flags before clearing them. A called entry
    // using the backup domain also snapshots during its history preparation.
    #[cfg(any(loader_entry = "reset", retention = "backup_registers"))]
    let flags = super::retained_state::reset_flags();
    #[cfg(all(loader_entry = "call", retention = "sram"))]
    let flags = {
        let rcc = embassy_stm32::pac::RCC;
        let flags = rcc.csr().read().0;
        rcc.csr().modify(|w| w.set_rmvf(true));
        flags
    };
    BOOT.reset_cause(flags)
}

/// The unique ID of the controller, in address order.
#[must_use]
pub fn unique_id() -> [u8; 12] {
    let base = embassy_stm32::pac::UID.uid(0).as_ptr().cast::<u8>();
    // SAFETY: the selected PAC exposes three read-only 32-bit identity
    // words. Preserve the radio's byte order and the volatile byte reads.
    core::array::from_fn(|i| unsafe { core::ptr::read_volatile(base.add(i)) })
}

/// Length and CRC-32 of the running application, as its transfer file has them:
/// the program with its padding, without the file's own checksums.
#[cfg(not(slot_image))]
#[must_use]
fn program() -> (u32, u32) {
    unsafe extern "C" {
        static __sidata: u32;
        static __sdata: u32;
        static __edata: u32;
    }
    let at = |symbol: *const u32| symbol as usize;
    let used = at(&raw const __sidata)
        .wrapping_add(at(&raw const __edata))
        .wrapping_sub(at(&raw const __sdata))
        .wrapping_sub(ACTIVE_TARGET.base() as usize);
    let len = ACTIVE_TARGET.program_len(used);
    // SAFETY: flash from the application's base to the end of its region, which
    // nothing writes while it runs.
    let bytes = unsafe { core::slice::from_raw_parts(ACTIVE_TARGET.base() as *const u8, len) };
    let mut crc = slot_image::Crc::new();
    crc.update(bytes);
    (len as u32, crc.finish())
}

/// Select the live vectors after the slot's RAM-independent entry has finished.
///
/// # Safety
/// Call once after RAM initialization, before driver setup, with interrupts masked.
pub unsafe fn prepare_runtime() -> u8 {
    #[cfg(loader_entry = "call")]
    {
        // SAFETY: the slot entry still masks interrupts. The runtime has initialized
        // RAM and has yet to initialize any driver.
        unsafe { super::handoff::select_runtime_vectors() };
        crate::drivers::debug_halt::freeze_supervisor_timers_on_halt();
    }
    take_reset_cause()
}

/// Report the length and CRC through the board's loader contract.
pub fn installed_image() -> Option<(u32, u32)> {
    #[cfg(slot_image)]
    {
        super::slot_identity::running_slot()
    }
    #[cfg(not(slot_image))]
    Some(program())
}
