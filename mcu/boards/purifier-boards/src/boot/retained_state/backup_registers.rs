//! Pre-init and fault recovery on the backup-register boards (Elite, 4,
//! 4 Pro and Smartmi). The 3H keeps the same policy with retained RAM
//! in ram.rs and resets inherited peripherals in ../handoff.rs.
//! For motor stalls, see `note_latch` and `was_latched` beside the
//! contact-stop record. The latch survives a warm reset independently
//! of the boot-attempt count.
//!
//! A start is counted in the backup registers until the application marks it
//! healthy. A fault before that mark stops the fan and resets, and the watchdog
//! turns a hang into the same. After three failed starts in a row the fourth does
//! not run the application: it hands over to the loader. The Elite, whose loader is not
//! known, stays stopped until a power cycle.
//!
//! A fault or a hang behind the mark starts the application again as well. The
//! third one stays stopped until a power cycle. Ten good minutes clear the count.
use crate::boot::identity::WATCHDOG_RESET;
pub use crate::drivers::watchdog::feed as feed_watchdog;
use crate::drivers::{buzzer, fan, watchdog};
use cortex_m::peripheral::{NVIC, SCB, SYST};
#[cfg(not(feature = "meb1"))]
use embassy_stm32::pac::rcc::regs;
use embassy_stm32::pac::{self, RCC};
use purifier_core::boot::{
    Action, AfterFault, after_fault, decode, encode, on_boot, on_late_stop, stopped, why,
};

/// Backup data registers 9 and 10 hold the attempt record, high half first. They
/// keep it over a reset, and unlike RAM no loader uses them as its stack. The
/// original firmware has marks of its own in registers 1 and 2.
const RECORD: [usize; 2] = [8, 9];

/// Backup data registers 7 and 8: the part of the main loop that runs, and why
/// the controller stopped.
const STEP: usize = 6;
const STOP: usize = 7;
/// Backup data register 11: stops of a healthy application that count.
const LATE: usize = 10;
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

/// Only local panel input may clear the latch. See apps/purifier/src/motor/mod.rs.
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
        #[cfg(not(feature = "meb1"))]
        w.set_bkpen(true);
        // On out of reset, but the loader comes first.
        #[cfg(feature = "meb1")]
        w.set_rtcapben(true);
        w.set_pwren(true);
    });
    #[cfg(not(feature = "meb1"))]
    pac::PWR.cr().modify(|w| w.set_dbp(true));
    #[cfg(feature = "meb1")]
    pac::PWR.cr1().modify(|w| w.set_dbp(true));
}

#[cfg(not(feature = "meb1"))]
fn keep(register: usize, value: u16) {
    pac::BKP.dr(register).write(|w| w.set_d(value));
}

#[cfg(not(feature = "meb1"))]
fn kept(register: usize) -> u16 {
    pac::BKP.dr(register).read().d()
}

/// The Elite's are 32 bits wide. Half of each is enough.
#[cfg(feature = "meb1")]
fn keep(register: usize, value: u16) {
    pac::RTC.bkpr(register).write(|w| w.set_bkp(value.into()));
}

#[cfg(feature = "meb1")]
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
    #[cfg(feature = "meb1")]
    let held: [u32; 20] = core::array::from_fn(|index| pac::RTC.bkpr(index).read().bkp());
    #[cfg(not(feature = "meb1"))]
    let held: [u16; 42] = core::array::from_fn(kept);
    RCC.bdcr().modify(|w| w.set_bdrst(true));
    RCC.bdcr().modify(|w| w.set_bdrst(false));
    for (register, value) in held.into_iter().enumerate() {
        #[cfg(feature = "meb1")]
        pac::RTC.bkpr(register).write(|w| w.set_bkp(value));
        #[cfg(not(feature = "meb1"))]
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

pub(in crate::boot) fn read_record() -> u32 {
    open_backup();
    let [high, low] = RECORD.map(|n| u32::from(kept(n)));
    high << 16 | low
}

/// The high half is always the signature, so a reset between the two writes
/// leaves the old or the new record, or none on the very first.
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

/// Iterations to wait for a clock, a few cycles each.
#[cfg(not(feature = "meb1"))]
const CLOCK_WAIT: usize = 100_000;

// A loader must not deliver an interrupt before the first instruction.
// Mask immediately, without touching either stack. Then let cortex-m-rt
// select our stack and vector table before calling the preparation hook.
core::arch::global_asm!(
    ".section .text.__wrap_Reset,\"ax\",%progbits",
    ".global __wrap_Reset",
    ".type __wrap_Reset,%function",
    ".thumb_func",
    "__wrap_Reset:",
    "cpsid i",
    "b __real_Reset",
    ".size __wrap_Reset, . - __wrap_Reset",
    ".section .text.__pre_init,\"ax\",%progbits",
    ".global __pre_init",
    ".type __pre_init,%function",
    ".thumb_func",
    "__pre_init:",
    "b {prepare}",
    ".size __pre_init, . - __pre_init",
    prepare = sym prepare,
);

/// Touches registers and its stack.
extern "C" fn prepare() {
    // A hang from here on ends in a reset, and the start counts as failed. The
    // application feeds it at fixed points until its main loop runs.
    watchdog::start();
    // SAFETY: once per reset, in thread mode, interrupts masked, before any
    // driver exists.
    let ready = unsafe { clean_up() };
    own_backup();
    let mut word = read_record();
    // The flags stay until they are cleared, also over later resets.
    let flags = RCC.csr().read();
    keep(FLAGS, (flags.0 >> 16) as u16);
    let stop = kept(STOP) as u8;
    keep(LAST, u16::from_be_bytes([kept(STEP) as u8, stop]));
    keep(STEP, 0);
    keep(STOP, 0);
    if flags.porrstf() {
        // A power cycle starts anew, also if something kept the registers alive.
        word = 0;
        note_latch(false);
    }
    RCC.csr().modify(|w| w.set_rmvf(true));
    if decode(word).is_none() {
        keep(LATE, 0);
    }
    let stopped = stopped(flags.0 & WATCHDOG_RESET != 0, stop);
    let late = on_late_stop(kept(LATE) as u8, decode(word) == Some(0), stopped);
    keep(LATE, late.count.into());
    if late.halt {
        halt()
    }
    let (action, next) = on_boot(word);
    write_record(next);
    if action == Action::ReturnToLoader {
        #[cfg(not(feature = "meb1"))]
        crate::boot::loader::enter();
        #[cfg(feature = "meb1")]
        halt()
    }
    if !ready {
        // An unknown clock, and nothing is driven yet. The attempt stays counted.
        SCB::sys_reset()
    }
}

/// Every block of this part that a firmware of this board uses, in the
/// peripheral reset registers.
/// Not the backup registers' block: they keep the notes of the last run.
#[cfg(feature = "vb4")]
const APB1_BLOCKS: u32 = 0x107e_c83f;
/// Not GPIOC: PC8 stays high from the loader on.
#[cfg(feature = "vb4")]
const APB2_BLOCKS: u32 = 0x0000_ffed;

/// PC8 most likely feeds the Wi-Fi module: low even for a moment, it starts
/// again. Drive it before anything else, and put the other pins of the port
/// back to inputs, as their reset does.
#[cfg(feature = "vb4")]
fn hold_wifi() {
    RCC.apb2enr().modify(|w| w.set_gpiocen(true));
    pac::GPIOC.bsrr().write(|w| w.set_bs(8, true));
    pac::GPIOC
        .cr(1)
        .write_value(pac::gpio::regs::Cr(0x4444_4442));
    pac::GPIOC
        .cr(0)
        .write_value(pac::gpio::regs::Cr(0x4444_4444));
}

/// Interrupt lines, 32 in each register.
const LINES: usize = if cfg!(feature = "meb1") { 4 } else { 2 };

/// Disable SysTick and inherited interrupts. GD32 boards return to the
/// internal oscillator before changing the PLL. Only the 4 Pro also resets
/// DMA and peripheral blocks while keeping the Wi-Fi supply asserted.
/// The watchdog stays active. A failed clock switch aborts startup.
unsafe fn clean_up() -> bool {
    // SAFETY: the caller has the core and the peripherals to itself.
    let nvic = unsafe {
        (*SYST::PTR).csr.write(0);
        &*NVIC::PTR
    };
    // SAFETY: masked anyway.
    nvic.icer
        .iter()
        .take(LINES)
        .for_each(|r| unsafe { r.write(u32::MAX) });
    #[cfg(feature = "vb4")]
    hold_wifi();
    // GD32 accepts a new multiplier only with the PLL off. Switch before
    // either the HAL clock setup or the 4 Pro's power block reset.
    #[cfg(not(feature = "meb1"))]
    if !on_internal_clock() {
        return false;
    }
    #[cfg(feature = "vb4")]
    reset_peripherals();
    // SAFETY: as above; pending PendSV and SysTick go too.
    unsafe {
        nvic.icpr.iter().take(LINES).for_each(|r| r.write(u32::MAX));
        (*SCB::PTR).icsr.write(1 << 27 | 1 << 25);
    }
    true
}

#[cfg(feature = "vb4")]
fn reset_peripherals() {
    RCC.ahbenr().modify(|w| {
        w.set_dma1en(true);
        w.set_dma2en(true);
    });
    for (dma, channels) in [(pac::DMA1, 7), (pac::DMA2, 5)] {
        for n in 0..channels {
            dma.ch(n).cr().write(|_| {});
        }
    }
    RCC.ahbenr().modify(|w| {
        w.set_dma1en(false);
        w.set_dma2en(false);
    });
    RCC.apb1rstr().write_value(regs::Apb1rstr(APB1_BLOCKS));
    RCC.apb2rstr().write_value(regs::Apb2rstr(APB2_BLOCKS));
    RCC.apb1rstr().write_value(regs::Apb1rstr(0));
    RCC.apb2rstr().write_value(regs::Apb2rstr(0));
    RCC.apb1enr().write_value(regs::Apb1enr(0));
    RCC.apb2enr().write_value(regs::Apb2enr(0));
}

#[cfg(not(feature = "meb1"))]
fn on_internal_clock() -> bool {
    let wait = |done: fn() -> bool| (0..CLOCK_WAIT).any(|_| done());
    RCC.cr().modify(|w| w.set_hsion(true));
    if !wait(|| RCC.cr().read().hsirdy()) {
        return false;
    }
    RCC.cfgr().modify(|w| w.set_sw(pac::rcc::vals::Sw::HSI));
    if !wait(|| RCC.cfgr().read().sws() == pac::rcc::vals::Sw::HSI) {
        return false;
    }
    RCC.cr().modify(|w| {
        w.set_pllon(false);
        w.set_csson(false);
        w.set_hseon(false);
    });
    if !wait(|| !RCC.cr().read().pllrdy()) {
        return false;
    }
    // The multiplier takes a write only while the PLL is off.
    RCC.cfgr().write_value(regs::Cfgr(0));
    true
}

/// The fan's timer is not clocked before the drivers exist.
pub(in crate::boot) fn stop_fan() {
    if crate::board::wiring::fan_clocked() {
        fan::emergency_stop();
    }
    buzzer::silence();
}

/// Take interrupts from here on: every driver and handler is ready. They were
/// masked before RAM was initialised.
pub fn unmask() {
    // SAFETY: called once by the application, outside any critical section.
    unsafe { crate::drivers::critical::unmask() }
}

/// Stop the fan, then reset. The next start decides whether it runs. Without a
/// valid record there is nothing to count with, and it stays stopped.
pub fn fault(why: u8) -> ! {
    cortex_m::interrupt::disable();
    stop_fan();
    note_stop(why);
    if after_fault(read_record()) == AfterFault::Reset {
        SCB::sys_reset()
    }
    halt()
}

fn halt() -> ! {
    cortex_m::interrupt::disable();
    loop {
        stop_fan();
        // Once started it cannot be stopped, and its reset would end the halt.
        feed_watchdog();
        cortex_m::asm::delay(10_000);
    }
}

/// The application runs. What stops it from here on is counted apart.
pub fn mark_healthy() {
    write_record(encode(0));
}

/// The application has run well for long enough.
pub fn forget_late_stops() {
    open_backup();
    keep(LATE, 0);
}
