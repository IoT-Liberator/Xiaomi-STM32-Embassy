//! Reset-persistent words of the 3H: the boot attempt record, the count of late stops
//! and the notes for `91:7`. The policy is shared, see [`purifier_core::boot`].
//! `mcu/apps/purifier/src/motor/mod.rs` restores the latch on warm starts.
//! `mcu/apps/purifier/src/ui/effects.rs` handles `Effect::RestartFan` and
//! forwards the local confirmation to that motor task. A cold power reset
//! clears the note. A panel power command does not clear it.
pub use purifier_core::boot::*;
/// Record address, outside linker RAM.
pub const RECORD_ADDR: u32 = 0x2003_fff0;
/// Bytes reserved at the top of physical RAM.
pub const RECORD_RESERVED: u32 = 16;
const _: () = assert!(RECORD_ADDR == crate::flash_map::RAM.end() - RECORD_RESERVED);
/// Late stops in bits 0 to 5. Bit 6 cancels saved power after a sustained
/// door opening. Bit 7: this run has its healthy mark. After three failed
/// starts the record is zero as well, so it cannot tell.
#[cfg(feature = "hal")]
const LATE: Word = Word(RECORD_ADDR + 4, 0x1A7E);
#[cfg(feature = "hal")]
const HEALTHY: u8 = 1 << 7;
#[cfg(feature = "hal")]
const CONTACT_STOP: u8 = 1 << 6;
#[cfg(feature = "hal")]
const _: () = assert!(LATE_LIMIT < CONTACT_STOP);
/// Bits 0 to 3 the step, 4 to 6 why it stopped, 7 the latched motor fault.
#[cfg(feature = "hal")]
const NOTE: Word = Word(RECORD_ADDR + 8, 0x4E07);
/// The note of the run before.
#[cfg(feature = "hal")]
const LAST: Word = Word(RECORD_ADDR + 12, 0x4E08);
#[cfg(feature = "hal")]
const LATCHED: u8 = 1 << 7;

/// A checked byte in the reserved RAM. Each change is one store.
#[cfg(feature = "hal")]
struct Word(u32, u16);
#[cfg(feature = "hal")]
impl Word {
    fn get(&self) -> u8 {
        // SAFETY: reserved physical RAM, excluded from all linker sections.
        untagged(self.1, unsafe { (self.0 as *const u32).read_volatile() }).unwrap_or(0)
    }
    fn set(&self, value: u8) {
        // SAFETY: as above.
        unsafe { (self.0 as *mut u32).write_volatile(tagged(self.1, value)) }
    }
}

/// Judge the stop before this start. Call once, before RAM is initialised, with the reset
/// flags as they are. False: this was the third late stop, stay stopped.
#[cfg(feature = "hal")]
#[must_use]
pub fn may_run() -> bool {
    use crate::boot::identity::{POWER, WATCHDOG_RESET};
    let flags = embassy_stm32::pac::RCC.csr().read().0;
    let (late, note) = if flags & POWER != 0 {
        (0, 0)
    } else {
        (LATE.get(), NOTE.get())
    };
    LAST.set(note);
    // A latched motor stays latched until someone clears it at the panel.
    NOTE.set(note & LATCHED);
    let stop = stopped(flags & WATCHDOG_RESET != 0, note >> 4 & 7);
    let cancelled = late & CONTACT_STOP;
    let late = on_late_stop(late & !(HEALTHY | CONTACT_STOP), late & HEALTHY != 0, stop);
    LATE.set(late.count | cancelled);
    !late.halt
}

/// The firmware enters its part `step`.
#[cfg(feature = "hal")]
pub fn note_step(step: u8) {
    critical_section::with(|_| NOTE.set(NOTE.get() & 0xf0 | step & 15));
}
/// Why the controller stops. The first reason stays. The caller lets nothing else run.
#[cfg(feature = "hal")]
pub fn note_stop(why: u8) {
    let note = NOTE.get();
    if note >> 4 & 7 == 0 {
        NOTE.set(note | (why & 7) << 4);
    }
}
/// On the fault screen, hold and confirm Touch. See crates/ui/src/keys/panel.rs
/// and apps/purifier/src/motor/mod.rs for the local RestartFan request.
/// Keep the motor's latch over a restart, or let it go.
#[cfg(feature = "hal")]
pub fn note_latch(latched: bool) {
    critical_section::with(|_| {
        let rest = NOTE.get() & !LATCHED;
        NOTE.set(if latched { rest | LATCHED } else { rest });
    });
}
/// Whether the motor was latched before this start.
#[cfg(feature = "hal")]
#[must_use]
pub fn was_latched() -> bool {
    LAST.get() & LATCHED != 0
}
/// Step and reason of the run before.
#[cfg(feature = "hal")]
#[must_use]
pub fn last_note() -> (u8, u8) {
    let note = LAST.get();
    (note & 15, note >> 4 & 7)
}
/// The firmware has run well for long enough.
#[cfg(feature = "hal")]
pub fn forget_late_stops() {
    critical_section::with(|_| LATE.set(HEALTHY | (LATE.get() & CONTACT_STOP)));
}
/// Preserve the cancellation even if thread mode cannot update the EEPROM.
#[cfg(feature = "hal")]
pub fn note_contact_stop() {
    critical_section::with(|_| LATE.set(LATE.get() | CONTACT_STOP));
}
/// A warm reset must not restore a cancelled power request.
#[cfg(feature = "hal")]
#[must_use]
pub fn power_cancelled() -> bool {
    critical_section::with(|_| LATE.get() & CONTACT_STOP != 0)
}
/// Called in the same critical section as the final timer write.
#[cfg(feature = "hal")]
pub(crate) fn note_drive_started() {
    let held = LATE.get();
    if held & CONTACT_STOP != 0 {
        LATE.set(held & !CONTACT_STOP);
    }
}
/// The next start is wanted: the update entry.
#[cfg(target_os = "none")]
pub fn clear_attempts() {
    // SAFETY: reserved physical RAM, excluded from all linker sections.
    unsafe { (RECORD_ADDR as *mut u32).write_volatile(encode(0)) }
}
/// Mark this boot healthy.
#[cfg(feature = "hal")]
pub fn mark_healthy() {
    critical_section::with(|_| LATE.set(LATE.get() | HEALTHY));

    // SAFETY: reserved physical RAM, excluded from all linker sections.
    unsafe { (RECORD_ADDR as *mut u32).write_volatile(encode(0)) }
}
/// Read the retained attempt count after an exception.
#[cfg(feature = "hal")]
pub(in crate::boot) fn read_record() -> u32 {
    // SAFETY: reserved physical RAM, excluded from all linker sections.
    unsafe { (RECORD_ADDR as *const u32).read_volatile() }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_record_is_outside_the_linked_ram() {
        assert_eq!(
            RECORD_ADDR,
            crate::flash_map::RAM.start + crate::flash_map::LINKED_RAM_LEN
        );
        assert!(crate::flash_map::RAM.contains(RECORD_ADDR, RECORD_RESERVED));
    }
}
