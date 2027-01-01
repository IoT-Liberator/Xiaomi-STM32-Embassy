//! State that survives a warm reset. A halted fan stays latched across
//! a restart. A contact stop takes precedence over an older EEPROM setting.
//! The board selects retained SRAM or backup registers for runtime history.
//! A called entry reserves its attempt word independently. The motor task
//! in `mcu/apps/purifier/src/motor/interrupt.rs` restores the latch before it can drive.
//! OLED local acknowledgements enter through `mcu/apps/purifier/src/ui/effects.rs`
//! and reach the motor through `mcu/crates/purifier-runtime/src/motor.rs`.
//! On Cortex-M0, `mcu/apps/purifier/segments.x` reserves a separate latch word
//! after the DMA buffer. `mcu/apps/purifier/src/runtime/cooperative/boot.rs` reads
//! and writes it. `mcu/apps/purifier/src/segment_keys.rs` handles local
//! acknowledgement.
#[cfg(loader_entry = "call")]
pub(super) use super::call_record::{read_record, write_record};

#[cfg(retention = "sram")]
#[allow(unsafe_code)]
mod ram;
#[cfg(retention = "sram")]
pub use ram::*;

#[cfg(retention = "backup_registers")]
mod backup_registers;
#[cfg(retention = "backup_registers")]
pub use backup_registers::*;

/// Initialize the selected runtime history after the called entry has already
/// counted this attempt without a stack.
#[cfg(loader_entry = "call")]
pub fn prepare_called_start() -> bool {
    #[cfg(retention = "sram")]
    return ram::prepare_history();

    #[cfg(retention = "backup_registers")]
    {
        backup_registers::begin_start();
        true
    }
}

/// Stop outputs without waiting for tasks or taking a critical section.
#[cfg(feature = "hal")]
pub(in crate::boot) fn stop_fan() {
    if crate::board::wiring::fan_clocked() {
        crate::drivers::fan::emergency_stop();
    }
    crate::drivers::buzzer::silence();
}

/// Stop first and preserve the original cause even if diagnostics panic.
/// BASEPRI is unchanged by exception entry and by masking interrupts. If a
/// critical section was interrupted, its RTT frame may still be open.
#[cfg(feature = "ports")]
pub fn fault(why: u8, diagnose: impl FnOnce()) -> ! {
    use core::sync::atomic::{AtomicBool, Ordering};
    static STOPPING: AtomicBool = AtomicBool::new(false);

    cortex_m::interrupt::disable();
    stop_fan();
    if !STOPPING.swap(true, Ordering::Relaxed) {
        note_stop(why);
        if !crate::drivers::critical::interrupted_a_critical_section() {
            diagnose();
            // The workspace configures nonblocking RTT.
            defmt::flush();
            stop_fan();
        }
    }
    reset_or_halt()
}

#[cfg(feature = "ports")]
fn reset_or_halt() -> ! {
    let record = read_record();
    use purifier_core::boot::{AfterFault, after_fault};
    if after_fault(record) == AfterFault::Reset {
        cortex_m::peripheral::SCB::sys_reset()
    }
    halt()
}

#[cfg(feature = "hal")]
pub(super) fn halt() -> ! {
    cortex_m::interrupt::disable();
    loop {
        stop_fan();
        // An active watchdog would reset the processor and end the halt.
        crate::drivers::watchdog::feed();
        // Reassert the stop roughly every millisecond while halted.
        cortex_m::asm::delay(crate::board::wiring::CLOCKS.sys / 1000);
    }
}
