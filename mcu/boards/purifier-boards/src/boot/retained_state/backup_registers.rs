//! Keep latched faults, startup attempts and the last stop in the backup domain.
//! Startup and loader handover are selected independently of the backup domain.
use crate::boot::identity::{BOOT, WATCHDOG_RESET};
use embassy_stm32::pac::{self, RCC};
use purifier_core::boot::{decode, encode, on_late_stop, stopped, why};

/// Backup data registers 9 and 10 hold the attempt record, high half first. They
/// keep it over a reset, and unlike RAM no loader uses them as its stack. The
/// original firmware has marks of its own in registers 1 and 2.
#[cfg(loader_entry = "reset")]
const RECORD: [usize; 2] = [8, 9];

/// Backup data registers 7 and 8: the part of the main loop that runs, and why
/// the controller stopped.
const STEP: usize = 6;
const STOP: usize = 7;
/// Backup data register 11: stops of a healthy application that count.
const LATE: usize = 10;
/// Called entry increments its attempt word before this backend runs.
#[cfg(loader_entry = "call")]
const HEALTHY: u16 = 1 << 15;
/// Registers 12 and 13: the reset flags this start has found, bits 16 to 31, and the
/// step and stop of the last run.
const FLAGS: usize = 11;
const LAST: usize = 12;
/// The motor may start again only after confirmation at the unit or a power cycle.
const LATCH: usize = 13;
const MOTOR_FAULT: u16 = 0x4d46;

/// Register 15 outlives a watchdog or pin reset even if the storage task
/// never wrote OFF. This cancellation is independent of the stall latch.
const CONTACT_STOP: usize = 14;
const POWER_CANCELLED: u16 = 0x4f46;

/// Cancel saved power even when an opening was first detected by polling.
pub fn note_contact_stop() {
    keep(CONTACT_STOP, POWER_CANCELLED);
}

/// Ignore saved power until a fresh request has passed the motor interlocks.
#[must_use]
pub fn power_cancelled() -> bool {
    kept(CONTACT_STOP) == POWER_CANCELLED
}

pub(crate) fn note_drive_started() {
    if power_cancelled() {
        keep(CONTACT_STOP, 0);
    }
}

/// Only local panel input may clear the latch. See apps/purifier/src/motor/interrupt.rs.
/// Record a change of the supervisor's motor fault latch.
pub fn note_latch(latched: bool) {
    keep(LATCH, if latched { MOTOR_FAULT } else { 0 });
}

/// The previous run stopped with a latched motor.
#[must_use]
pub fn was_latched() -> bool {
    kept(LATCH) == MOTOR_FAULT
}

/// Clock the backup registers and allow writes. The fault path comes here too.
fn open_backup() {
    RCC.apb1enr().modify(|w| {
        #[cfg(not(stm32f4))]
        w.set_bkpen(true);
        // On out of reset, but the loader comes first.
        #[cfg(stm32f4)]
        w.set_rtcapben(true);
        w.set_pwren(true);
    });
    #[cfg(not(stm32f4))]
    pac::PWR.cr().modify(|w| w.set_dbp(true));
    #[cfg(stm32f4)]
    pac::PWR.cr1().modify(|w| w.set_dbp(true));
}

#[cfg(not(stm32f4))]
fn keep(register: usize, value: u16) {
    pac::BKP.dr(register).write(|w| w.set_d(value));
}

#[cfg(not(stm32f4))]
fn kept(register: usize) -> u16 {
    pac::BKP.dr(register).read().d()
}

/// The Elite's are 32 bits wide. Half of each is enough.
#[cfg(stm32f4)]
fn keep(register: usize, value: u16) {
    pac::RTC.bkpr(register).write(|w| w.set_bkp(value.into()));
}

#[cfg(stm32f4)]
fn kept(register: usize) -> u16 {
    pac::RTC.bkpr(register).read().bkp() as u16
}

/// Take the backup domain from whoever chose a clock for its RTC, and keep what the
/// registers hold.
///
/// The choice stays until the domain is reset. The HAL wants none and would reset the domain
/// itself, when this start is already counted: the record and the notes would be gone.
fn own_backup() {
    open_backup();
    let now = RCC.bdcr().read();
    if now.rtcsel() == pac::rcc::vals::Rtcsel::DISABLE && !now.rtcen() && !now.lseon() {
        return;
    }
    // Keep the entire data bank, including the loader's marks and the upper
    // halves of the Elite's 32-bit words. Our attempt record uses two halfwords.
    #[cfg(stm32f4)]
    let held: [u32; 20] = core::array::from_fn(|index| pac::RTC.bkpr(index).read().bkp());
    #[cfg(not(stm32f4))]
    let held: [u16; 42] = core::array::from_fn(kept);
    RCC.bdcr().modify(|w| w.set_bdrst(true));
    RCC.bdcr().modify(|w| w.set_bdrst(false));
    for (register, value) in held.into_iter().enumerate() {
        #[cfg(stm32f4)]
        pac::RTC.bkpr(register).write(|w| w.set_bkp(value));
        #[cfg(not(stm32f4))]
        keep(register, value);
    }
}

/// The main loop enters its part `step`. Backup registers do not wear.
pub fn note_step(step: u8) {
    keep(STEP, step.into());
}

/// Why the controller stops, see `purifier_core::boot::why`. A hand-over stays one.
pub fn note_stop(stop: u8) {
    open_backup();
    if kept(STOP) == why::HAND_OVER.into() {
        return;
    }
    keep(STOP, stop.into());
}

/// The part that ran last before this start, and why it stopped.
pub fn last_note() -> (u8, u8) {
    let [step, stop] = kept(LAST).to_be_bytes();
    (step, stop)
}

#[cfg(loader_entry = "reset")]
pub(in crate::boot) fn read_record() -> u32 {
    open_backup();
    let [high, low] = RECORD.map(|n| u32::from(kept(n)));
    high << 16 | low
}

/// The high half is always the signature, so a reset between the two writes
/// leaves the old or the new record, or none on the very first.
#[cfg(loader_entry = "reset")]
pub(in crate::boot) fn write_record(word: u32) {
    open_backup();
    for (n, half) in RECORD.into_iter().zip([word >> 16, word & 0xffff]) {
        keep(n, half as u16);
    }
}

/// The reset flags this start has found, where the register has them.
pub(in crate::boot) fn reset_flags() -> u32 {
    u32::from(kept(FLAGS)) << 16
}

/// Snapshot reset flags and judge the previous stop before RAM initialization.
/// Return the retained start count, cleared when a cold start was observed.
pub(in crate::boot) fn begin_start() -> u32 {
    own_backup();
    let mut word = super::read_record();
    // The flags stay until they are cleared, also over later resets.
    let flags = RCC.csr().read();
    keep(FLAGS, (flags.0 >> 16) as u16);
    let recovery = BOOT.recovery(flags.0);
    let (step, stop) = if recovery.keep_history {
        (kept(STEP) as u8, kept(STOP) as u8)
    } else {
        keep(CONTACT_STOP, 0);
        (0, 0)
    };
    keep(LAST, u16::from_be_bytes([step, stop]));
    keep(STEP, 0);
    keep(STOP, 0);
    if recovery.cold {
        // A power cycle starts anew, also if something kept the registers alive.
        word = 0;
        note_latch(false);
    }
    RCC.csr().modify(|w| w.set_rmvf(true));
    if decode(word).is_none() {
        keep(LATE, 0);
    }
    let stopped = stopped(flags.0 & WATCHDOG_RESET != 0, stop);
    let prior_late = kept(LATE);
    #[cfg(loader_entry = "call")]
    let healthy = prior_late & HEALTHY != 0;
    #[cfg(loader_entry = "reset")]
    let healthy = decode(word) == Some(0);
    let late = on_late_stop(prior_late as u8, healthy, stopped);
    keep(LATE, late.count.into());
    if late.halt {
        super::halt()
    }
    word
}

/// The application runs. What stops it from here on is counted apart.
pub fn mark_healthy() {
    #[cfg(loader_entry = "call")]
    keep(LATE, kept(LATE) | HEALTHY);
    super::write_record(encode(0));
}

/// The application has run well for long enough.
pub fn forget_late_stops() {
    open_backup();
    #[cfg(loader_entry = "call")]
    keep(LATE, kept(LATE) & HEALTHY);
    #[cfg(loader_entry = "reset")]
    keep(LATE, 0);
}
