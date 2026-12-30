//! State that survives a warm reset. A halted fan stays latched across
//! a restart. A contact stop takes precedence over an older EEPROM setting.
//! Both records also hold the attempt count and the last stop reason.
//!
//! The 3H reserves the top of SRAM (ram.rs). A loader that uses that RAM
//! requires the backup domain instead (backup_registers.rs). The motor task
//! in `mcu/apps/purifier/src/motor/mod.rs` restores the latch before it can drive.
//! OLED local acknowledgements enter through `mcu/apps/purifier/src/ui/effects.rs`
//! and reach the motor through `mcu/crates/purifier-runtime/src/motor.rs`.
//! On Cortex-M0, `mcu/apps/purifier/segments.x` reserves a separate latch word
//! after the DMA buffer. `mcu/apps/purifier/src/runtime/segments/boot.rs` reads
//! and writes it. `mcu/apps/purifier/src/segment_keys.rs` handles local
//! acknowledgement.
#[cfg(not(feature = "backup-registers"))]
#[allow(unsafe_code)]
mod ram;
#[cfg(not(feature = "backup-registers"))]
pub use ram::*;

#[cfg(feature = "backup-registers")]
#[allow(unsafe_code)]
mod backup_registers;
#[cfg(feature = "backup-registers")]
pub use backup_registers::*;

/// Stop outputs without waiting for tasks or taking a critical section.
#[cfg(feature = "hal")]
pub(in crate::boot) fn stop_fan() {
    if crate::board::wiring::fan_clocked() {
        crate::drivers::fan::emergency_stop();
    }
    crate::drivers::buzzer::silence();
}

/// Stop immediately, then apply the retained boot record's fault policy.
#[cfg(feature = "hal")]
pub fn fault(why: u8) -> ! {
    cortex_m::interrupt::disable();
    stop_fan();
    note_stop(why);
    let record = read_record();
    use purifier_core::boot::{AfterFault, after_fault};
    if after_fault(record) == AfterFault::Reset {
        cortex_m::peripheral::SCB::sys_reset()
    }
    halt()
}

/// Run diagnostics only after stopping outputs and masking interrupts.
#[cfg(feature = "ports")]
pub fn fault_with_diagnostics(why: u8, diagnose: impl FnOnce()) -> ! {
    cortex_m::interrupt::disable();
    stop_fan();
    use core::sync::atomic::{AtomicBool, Ordering};
    static LOGGING: AtomicBool = AtomicBool::new(false);
    // RTT is configured without blocking. A nested panic must never
    // enter the logger a second time, even from a different exception.
    if !LOGGING.swap(true, Ordering::Relaxed) {
        diagnose();
        defmt::flush();
    }
    // Reassert the stop before recording the reason and requesting a reset.
    fault(why)
}

#[cfg(feature = "hal")]
fn halt() -> ! {
    cortex_m::interrupt::disable();
    loop {
        stop_fan();
        // An active watchdog would reset the processor and end the halt.
        crate::drivers::watchdog::feed();
        // Reassert the stop roughly every millisecond while halted.
        cortex_m::asm::delay(crate::board::wiring::CLOCKS.sys / 1000);
    }
}
