//! 4 Pro: what happens before the application, after a fault and when the
//! main loop stops.
//!
//! A start is counted in the backup registers until the application marks it
//! healthy. A fault before that mark stops the fan and resets, and the watchdog
//! turns a hang into the same. After three failed starts in a row the fourth
//! does not run the application: with the `stock-loader` feature it hands over
//! to the loader, without it the controller stays stopped.
//!
//! A fault or a hang behind the mark starts the application again as well. The
//! third one stays stopped until a power cycle. Ten good minutes clear the count.
use super::{buzzer, fan};
use core::ptr;
use cortex_m::peripheral::{NVIC, SCB, SYST};
use embassy_stm32::pac::{self, IWDG, RCC, rcc::regs};
use purifier_core::boot::{Action, decode, encode, on_boot};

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
/// The one that ends it until a power cycle.
const LATE_LIMIT: u16 = 3;

/// Clock the backup registers and allow writes. The fault path comes here too.
fn open_backup() {
    RCC.apb1enr().modify(|w| {
        w.set_bkpen(true);
        w.set_pwren(true);
    });
    pac::PWR.cr().modify(|w| w.set_dbp(true));
}

/// The main loop enters its part `step`. Backup registers do not wear.
pub fn note_step(step: u8) {
    pac::BKP.dr(STEP).write(|w| w.set_d(step.into()));
}

/// Two of the values of [`note_stop`].
const PANIC: u8 = 1;
const FAULT: u8 = 2;

/// Why the controller stops: 1 panic, 2 fault, 3 motor deadline, 4 no host.
pub fn note_stop(stop: u8) {
    open_backup();
    pac::BKP.dr(STOP).write(|w| w.set_d(stop.into()));
}

/// The part that ran last before this start, and why it stopped.
pub fn last_note() -> (u8, u8) {
    // SAFETY: as in `reset_flags`.
    let word = unsafe { ptr::read_volatile(NOTE) };
    (word as u8, (word >> 8) as u8)
}

/// What this start has found of the last one, next to the flags.
const NOTE: *mut u32 = 0x2000_bff8 as *mut u32;

pub(super) fn read_record() -> u32 {
    open_backup();
    let [high, low] = RECORD.map(|n| u32::from(pac::BKP.dr(n).read().d()));
    high << 16 | low
}

/// The high half is always the signature, so a reset between the two writes
/// leaves the old or the new record, or none on the very first.
pub(super) fn write_record(word: u32) {
    open_backup();
    for (n, half) in RECORD.into_iter().zip([word >> 16, word & 0xffff]) {
        pac::BKP.dr(n).write(|w| w.set_d(half as u16));
    }
}

/// The reset flags this start has found, in the last 16 bytes of RAM. They are
/// not linked.
const FLAGS: *mut u32 = 0x2000_bff4 as *mut u32;

pub(super) fn reset_flags() -> u32 {
    // SAFETY: aligned RAM that no section and no stack uses, written before the
    // application starts.
    unsafe { ptr::read_volatile(FLAGS) }
}

/// 3 s: the 40 kHz clock divided by 32.
const WATCHDOG_RELOAD: u16 = 3750;

/// Iterations to wait for a clock, a few cycles each.
const CLOCK_WAIT: usize = 100_000;

// Runs before RAM is initialised, on the stack `set-sp` has just selected.
// Interrupts are masked first: what the loader leaves enabled is unknown.
core::arch::global_asm!(
    ".section .text.__pre_init,\"ax\",%progbits",
    ".global __pre_init",
    ".type __pre_init,%function",
    ".thumb_func",
    "__pre_init:",
    "cpsid i",
    "b {prepare}",
    ".size __pre_init, . - __pre_init",
    prepare = sym prepare,
);

/// Touches registers and its stack, and the word for the reset flags.
extern "C" fn prepare() {
    // A hang from here on ends in a reset, and the start counts as failed. The
    // application feeds it at fixed points until its main loop runs.
    start_watchdog();
    // SAFETY: once per reset, in thread mode, interrupts masked, before any
    // driver exists.
    let ready = unsafe { clean_up() };
    let mut word = read_record();
    // The flags stay until they are cleared, also over later resets.
    let flags = RCC.csr().read();
    let watchdog = flags.iwdgrstf();
    // SAFETY: aligned RAM that no section and no stack uses.
    unsafe { ptr::write_volatile(FLAGS, flags.0) };
    open_backup();
    let [step, stop] = [STEP, STOP].map(|n| pac::BKP.dr(n).read().d() as u8);
    // SAFETY: as above.
    unsafe { ptr::write_volatile(NOTE, u32::from(step) | u32::from(stop) << 8) };
    note_step(0);
    note_stop(0);
    if flags.porrstf() {
        // A power cycle starts anew, also if something kept the registers alive.
        word = 0;
    }
    RCC.csr().modify(|w| w.set_rmvf(true));
    let late = pac::BKP.dr(LATE);
    if decode(word) != Some(0) {
        // A first start, or one that failed. Those have a count of their own.
        if decode(word).is_none() {
            late.write(|w| w.set_d(0));
        }
    } else if watchdog || matches!(stop, PANIC | FAULT) {
        // The healthy application hung or failed.
        let count = late.read().d().saturating_add(1);
        late.write(|w| w.set_d(count));
        if count >= LATE_LIMIT {
            halt()
        }
    }
    let (action, next) = on_boot(word);
    write_record(next);
    if action == Action::ReturnToLoader {
        #[cfg(feature = "stock-loader")]
        super::loader::enter();
        #[cfg(not(feature = "stock-loader"))]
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
const APB1_BLOCKS: u32 = 0x107e_c83f;
/// Not GPIOC: PC8 stays high from the loader on.
const APB2_BLOCKS: u32 = 0x0000_ffed;

/// PC8 most likely feeds the Wi-Fi module: low even for a moment, it starts
/// again. Drive it before anything else, and put the other pins of the port
/// back to inputs, as their reset does.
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

/// Put back to reset what the stage before may have left running: SysTick,
/// interrupts, the clock, DMA channels and the peripherals. The watchdog
/// cannot be stopped. False: the core is not on its internal oscillator.
unsafe fn clean_up() -> bool {
    // SAFETY: the caller has the core and the peripherals to itself.
    let nvic = unsafe {
        (*SYST::PTR).csr.write(0);
        &*NVIC::PTR
    };
    // 60 lines. SAFETY: masked anyway.
    nvic.icer
        .iter()
        .take(2)
        .for_each(|r| unsafe { r.write(u32::MAX) });
    hold_wifi();
    // The clock first: a reset of the power block ends the mode that the
    // fastest clocks need.
    if !on_internal_clock() {
        return false;
    }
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
    // SAFETY: as above; pending PendSV and SysTick go too.
    unsafe {
        nvic.icpr.iter().take(2).for_each(|r| r.write(u32::MAX));
        (*SCB::PTR).icsr.write(1 << 27 | 1 << 25);
    }
    true
}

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
pub(super) fn stop_fan() {
    if RCC.apb1enr().read().tim4en() {
        fan::emergency_stop();
    }
    buzzer::silence();
}

/// Take interrupts from here on: every driver and handler is ready. They were
/// masked before RAM was initialised.
pub fn unmask() {
    // SAFETY: called once by the application, outside any critical section.
    unsafe { cortex_m::interrupt::enable() }
}

/// Stop the fan, then reset. The next start decides whether it runs. Without a
/// valid record there is nothing to count with, and it stays stopped.
pub fn fault(why: u8) -> ! {
    cortex_m::interrupt::disable();
    stop_fan();
    note_stop(why);
    if decode(read_record()).is_some() {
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
    pac::BKP.dr(LATE).write(|w| w.set_d(0));
}

/// Start the 3 s watchdog.
fn start_watchdog() {
    IWDG.kr().write(|w| w.set_key(pac::iwdg::vals::Key::ENABLE));
    IWDG.pr()
        .write(|w| w.set_pr(pac::iwdg::vals::Pr::DIVIDE_BY32));
    IWDG.rlr().write(|w| w.set_rl(WATCHDOG_RELOAD));
    IWDG.kr().write(|w| w.set_key(pac::iwdg::vals::Key::START));
    feed_watchdog();
}

/// Restart the watchdog's 3 s.
pub fn feed_watchdog() {
    IWDG.kr().write(|w| w.set_key(pac::iwdg::vals::Key::RESET));
}
