//! Reset reason, chip identity and running-image metadata reported to the host.

/// Only the reset sources specified by the board clear its startup history.
pub(super) const POWER: u32 = crate::board::wiring::REFERENCE.hardware().boot().power_mask;
/// A stalled application is reset by the independent watchdog.
pub(super) use purifier_models::boot::WATCHDOG_RESET;

/// Why the controller started, in MIIO 15:6 numbers. Call once per start.
#[must_use]
pub fn take_reset_cause() -> u8 {
    // The reset entry consumes the flags and keeps a copy.
    #[cfg(loader_entry = "reset")]
    let flags = super::retained_state::reset_flags();
    #[cfg(loader_entry = "call")]
    let flags = {
        let rcc = embassy_stm32::pac::RCC;
        let flags = rcc.csr().read().0;
        rcc.csr().modify(|w| w.set_rmvf(true));
        flags
    };
    crate::board::wiring::REFERENCE
        .hardware()
        .boot()
        .reset_cause(flags)
}

/// The unique ID of the controller, in address order.
#[must_use]
pub fn unique_id() -> [u8; 12] {
    const AT: usize = if cfg!(stm32f4) {
        0x1FFF_7A10
    } else {
        0x1FFF_F7E8
    };
    // SAFETY: twelve bytes of read-only system memory from AT.
    core::array::from_fn(|i| unsafe { core::ptr::read_volatile((AT as *const u8).add(i)) })
}

/// Length and CRC-32 of the running application, as its transfer file has them:
/// the program with its padding, without the file's own checksums.
#[cfg(not(slot_image))]
#[must_use]
pub fn program(target: purifier_models::Model) -> (u32, u32) {
    unsafe extern "C" {
        static __sidata: u32;
        static __sdata: u32;
        static __edata: u32;
    }
    let at = |symbol: *const u32| symbol as usize;
    let used = at(&raw const __sidata)
        .wrapping_add(at(&raw const __edata))
        .wrapping_sub(at(&raw const __sdata))
        .wrapping_sub(target.base() as usize);
    let len = target.program_len(used);
    // SAFETY: flash from the application's base to the end of its region, which
    // nothing writes while it runs.
    let bytes = unsafe { core::slice::from_raw_parts(target.base() as *const u8, len) };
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
pub fn installed_image(model: purifier_models::Model) -> Option<(u32, u32)> {
    #[cfg(slot_image)]
    {
        let _ = model;
        super::slot_identity::running_slot()
    }
    #[cfg(not(slot_image))]
    Some(program(model))
}
