//! Attempt, motor latch, late-stop and diagnostic records above the stack.
//! The motor task restores a warm start latch before enabling the drive.
const RECORD_ADDR: u32 = crate::board::ACTIVE_TARGET.memory().retained.start;

#[cfg(loader_entry = "reset")]
pub(in crate::boot) fn read_record() -> u32 {
    // SAFETY: the aligned first word is outside all linker sections.
    unsafe { (RECORD_ADDR as *const u32).read_volatile() }
}

#[cfg(loader_entry = "reset")]
pub(in crate::boot) fn write_record(record: u32) {
    // SAFETY: the aligned first word is outside all linker sections.
    unsafe { (RECORD_ADDR as *mut u32).write_volatile(record) }
}

#[cfg(loader_entry = "reset")]
pub(in crate::boot) fn begin_start() -> u32 {
    use crate::boot::identity::BOOT;
    let rcc = embassy_stm32::pac::RCC;
    let flags = rcc.csr().read().0;
    let word = if BOOT.recovery(flags).cold {
        0
    } else {
        read_record()
    };
    let ready = restore_history(flags, |note| {
        // This snapshot is written at every reset entry before any caller reads it.
        // SAFETY: LAST_ADDR is an aligned word outside all linker sections.
        unsafe { (LAST_ADDR as *mut u32).write_volatile(flags & 0xffff_0000 | u32::from(note)) };
    });
    rcc.csr().modify(|w| w.set_rmvf(true));
    if !ready {
        super::halt();
    }
    word
}

#[cfg(loader_entry = "reset")]
pub(in crate::boot) fn reset_flags() -> u32 {
    last_snapshot() & 0xffff_0000
}

#[cfg(loader_entry = "reset")]
fn last_snapshot() -> u32 {
    // SAFETY: begin_start initialized the reserved word before runtime.
    unsafe { (LAST_ADDR as *const u32).read_volatile() }
}

use purifier_core::boot::{LATE_LIMIT, encode, on_late_stop, stopped, tagged, untagged};
/// Late stops in bits 0 to 5. Bit 6 cancels saved power after a sustained
/// door opening. Bit 7: this run has its healthy mark. After three failed
/// starts the record is zero as well, so it cannot tell.
const LATE: Word = Word(RECORD_ADDR + 4, 0x1A7E);
const HEALTHY: u8 = 1 << 7;
const CONTACT_STOP: u8 = 1 << 6;
const _: () = assert!(LATE_LIMIT < CONTACT_STOP);
/// Bits 0 to 3 the step, 4 to 6 why it stopped, 7 the latched motor fault.
const NOTE: Word = Word(RECORD_ADDR + 8, 0x4E07);
/// The note of the run before.
const LAST_ADDR: u32 = RECORD_ADDR + 12;
#[cfg(loader_entry = "call")]
const LAST: Word = Word(LAST_ADDR, 0x4E08);
const LATCHED: u8 = 1 << 7;

/// A checked byte in the reserved RAM. Each change is one store.
struct Word(u32, u16);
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
#[cfg(loader_entry = "call")]
pub(super) fn prepare_history() -> bool {
    restore_history(embassy_stm32::pac::RCC.csr().read().0, |note| {
        LAST.set(note)
    })
}

fn restore_history(flags: u32, save_note: impl FnOnce(u8)) -> bool {
    use crate::boot::identity::{BOOT, WATCHDOG_RESET};
    let recovery = BOOT.recovery(flags);
    let (late, note) = if !recovery.cold {
        (LATE.get(), NOTE.get())
    } else {
        (0, 0)
    };
    save_note(note);
    // A warm restart still needs a local acknowledgement of any stall.
    NOTE.set(note & LATCHED);
    let stop = stopped(flags & WATCHDOG_RESET != 0, note >> 4 & 7);
    let cancelled = late & CONTACT_STOP;
    let late = on_late_stop(late & !(HEALTHY | CONTACT_STOP), late & HEALTHY != 0, stop);
    LATE.set(late.count | cancelled);
    !late.halt
}

/// The firmware enters its part `step`.
pub fn note_step(step: u8) {
    critical_section::with(|_| NOTE.set(NOTE.get() & 0xf0 | step & 15));
}
/// Why the controller stops. The first reason stays. The caller lets nothing else run.
pub fn note_stop(why: u8) {
    let note = NOTE.get();
    if note >> 4 & 7 == 0 {
        NOTE.set(note | (why & 7) << 4);
    }
}
/// On the fault screen, hold and confirm Touch. See crates/ui/src/keys/panel.rs
/// and apps/purifier/src/motor/interrupt.rs for the local RestartFan request.
/// Keep the motor's latch over a restart, or let it go.
pub fn note_latch(latched: bool) {
    critical_section::with(|_| {
        let rest = NOTE.get() & !LATCHED;
        NOTE.set(if latched { rest | LATCHED } else { rest });
    });
}
/// Whether the motor was latched before this start.
#[must_use]
pub fn was_latched() -> bool {
    previous_note() & LATCHED != 0
}
/// Step and reason of the run before.
#[must_use]
pub fn last_note() -> (u8, u8) {
    let note = previous_note();
    (note & 15, note >> 4 & 7)
}
fn previous_note() -> u8 {
    #[cfg(loader_entry = "call")]
    return LAST.get();
    #[cfg(loader_entry = "reset")]
    return last_snapshot() as u8;
}

/// The firmware has run well for long enough.
pub fn forget_late_stops() {
    critical_section::with(|_| LATE.set(HEALTHY | (LATE.get() & CONTACT_STOP)));
}
/// Preserve the cancellation even if thread mode cannot update the EEPROM.
pub fn note_contact_stop() {
    critical_section::with(|_| LATE.set(LATE.get() | CONTACT_STOP));
}
/// A warm reset must not restore a cancelled power request.
#[must_use]
pub fn power_cancelled() -> bool {
    critical_section::with(|_| LATE.get() & CONTACT_STOP != 0)
}
/// Called in the same critical section as the final timer write.
pub(crate) fn note_drive_started() {
    let held = LATE.get();
    if held & CONTACT_STOP != 0 {
        LATE.set(held & !CONTACT_STOP);
    }
}
/// Mark this boot healthy.
pub fn mark_healthy() {
    critical_section::with(|_| LATE.set(LATE.get() | HEALTHY));
    super::write_record(encode(0));
}
