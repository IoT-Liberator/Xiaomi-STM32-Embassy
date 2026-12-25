//! What happens before the application, after a fault and when the main loop
//! stops.
//!
//! A start is counted in the backup registers until the application marks it
//! healthy. A fault before that mark stops the fan and resets, and the watchdog
//! turns a hang into the same. After three failed starts in a row the fourth does
//! not run the application: it hands over to the loader. The Elite, whose loader is not
//! known, stays stopped until a power cycle.
//!
//! A fault or a hang behind the mark starts the application again as well. The
//! third one stays stopped until a power cycle. Ten good minutes clear the count.
use super::{
    Kind,
    identify::{self, Found},
};
use super::{buzzer, fan};
use cortex_m::peripheral::{NVIC, SCB, SYST};
#[cfg(not(feature = "f412"))]
use embassy_stm32::pac::rcc::regs;
use embassy_stm32::pac::{self, IWDG, RCC};
use purifier_core::boot::{Action, decode, encode, on_boot, on_late_stop, stopped, why};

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

/// Register 14: the board of this run.
const BOARD: usize = 13;

pub(super) fn keep_kind(kind: u16) {
    open_backup();
    keep(BOARD, kind);
}

pub(super) fn kept_kind() -> u16 {
    kept(BOARD)
}

/// Clock the backup registers and allow writes. The fault path comes here too.
fn open_backup() {
    RCC.apb1enr().modify(|w| {
        #[cfg(not(feature = "f412"))]
        w.set_bkpen(true);
        // On out of reset, but the loader comes first.
        #[cfg(feature = "f412")]
        w.set_rtcapben(true);
        w.set_pwren(true);
    });
    #[cfg(not(feature = "f412"))]
    pac::PWR.cr().modify(|w| w.set_dbp(true));
    #[cfg(feature = "f412")]
    pac::PWR.cr1().modify(|w| w.set_dbp(true));
}

#[cfg(not(feature = "f412"))]
fn keep(register: usize, value: u16) {
    pac::BKP.dr(register).write(|w| w.set_d(value));
}

#[cfg(not(feature = "f412"))]
fn kept(register: usize) -> u16 {
    pac::BKP.dr(register).read().d()
}

/// The Elite's are 32 bits wide. Half of each is enough.
#[cfg(feature = "f412")]
fn keep(register: usize, value: u16) {
    pac::RTC.bkpr(register).write(|w| w.set_bkp(value.into()));
}

#[cfg(feature = "f412")]
fn kept(register: usize) -> u16 {
    pac::RTC.bkpr(register).read().bkp() as u16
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

pub(super) fn read_record() -> u32 {
    open_backup();
    let [high, low] = RECORD.map(|n| u32::from(kept(n)));
    high << 16 | low
}

/// The high half is always the signature, so a reset between the two writes
/// leaves the old or the new record, or none on the very first.
pub(super) fn write_record(word: u32) {
    open_backup();
    for (n, half) in RECORD.into_iter().zip([word >> 16, word & 0xffff]) {
        keep(n, half as u16);
    }
}

/// The reset flags this start has found, where the register has them.
pub(super) fn reset_flags() -> u32 {
    u32::from(kept(FLAGS)) << 16
}

/// 3 s of the internal slow clock divided by 32.
const WATCHDOG_RELOAD: u16 = if cfg!(feature = "f412") { 3000 } else { 3750 };

/// Iterations to wait for a clock, a few cycles each.
const CLOCK_WAIT: usize = 100_000;

// Runs before RAM is initialised, on the stack `set-sp` has just selected.
// Interrupts are masked first: what the loader leaves enabled is unknown.
#[cfg(not(feature = "uni"))]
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

/// Give the clock behind the backup registers the one setting that Embassy asks for
/// later: the internal slow clock, as the original firmware has it. Any other one it takes
/// back with a reset of all these registers, and with them the board and the count of
/// failed starts. The loader of the 3H leaves such a one behind.
fn own_backup() {
    use embassy_stm32::pac::rcc::vals::Rtcsel;
    open_backup();
    let now = RCC.bdcr().read();
    let free = matches!(now.rtcsel(), Rtcsel::DISABLE | Rtcsel::LSI);
    if !free || now.lseon() || now.lsebyp() {
        // Only a reset ends another choice.
        RCC.bdcr().modify(|w| w.set_bdrst(true));
        RCC.bdcr().modify(|w| w.set_bdrst(false));
    }
    RCC.bdcr().modify(|w| {
        w.set_rtcsel(Rtcsel::LSI);
        w.set_rtcen(true);
    });
}

/// Touches registers and its stack.
pub extern "C" fn prepare() {
    // A hang from here on ends in a reset, and the start counts as failed. The
    // application feeds it at fixed points until its main loop runs.
    start_watchdog();
    own_backup();
    // SAFETY: once per reset, in thread mode, interrupts masked, before any
    // driver exists.
    let ready = match unsafe { find_board() } {
        Some(found) => {
            settle(found);
            // SAFETY: as above.
            unsafe { clean_up() }
        }
        None => false,
    };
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
        keep(LATCH, 0);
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
        super::loader::enter()
    }
    if !ready {
        // An unknown clock, and nothing is driven yet. The attempt stays counted.
        SCB::sys_reset()
    }
}

/// Find the board with the core on its internal clock. None: that clock did not start.
unsafe fn find_board() -> Option<Found> {
    // The notes of the last run can be read from here on.
    open_backup();
    // What the file names comes first: this pin cannot wait for the answers.
    #[cfg(not(feature = "f412"))]
    if identify::named() == Some(Kind::Vb4) {
        hold_wifi();
    }
    // SAFETY: the caller has the core to itself.
    unsafe { (*SYST::PTR).csr.write(0) };
    on_internal_clock().then(identify::find)
}

fn settle(found: Found) {
    match found {
        Found::Board(kind) => identify::remember(kind),
        Found::WrongFile(named) => {
            identify::remember(named);
            super::loader::enter()
        }
        Found::Unknown => loop {
            // Nothing is driven on a board that nobody knows.
            feed_watchdog();
        },
    }
}

/// What the loader of the 3H leaves running. The ports keep their levels: which of them
/// the Wi-Fi module depends on is not known. The backup registers have no reset here.
#[cfg(feature = "f412")]
fn reset_peripherals() {
    use embassy_stm32::pac::rcc::regs;
    // GPIOA to GPIOH. On the 3H nothing outside depends on them.
    let ports = if identify::kind() == Kind::Mb3 {
        0
    } else {
        0xFF
    };
    RCC.ahb1rstr().write_value(regs::Ahb1rstr(!ports));
    RCC.apb1rstr().write_value(regs::Apb1rstr(u32::MAX));
    RCC.apb2rstr().write_value(regs::Apb2rstr(u32::MAX));
    RCC.ahb1rstr().write_value(regs::Ahb1rstr(0));
    RCC.apb1rstr().write_value(regs::Apb1rstr(0));
    RCC.apb2rstr().write_value(regs::Apb2rstr(0));
    RCC.apb1enr().write_value(regs::Apb1enr(0x400));
    RCC.apb2enr().write_value(regs::Apb2enr(0x8000));
}

/// The internal 16 MHz, with the PLL off and the prescalers as after a reset. A PLL can
/// only be set up while it stands.
#[cfg(feature = "f412")]
fn on_internal_clock() -> bool {
    use embassy_stm32::pac::rcc::{regs, vals::Sw};
    let wait = |done: fn() -> bool| (0..CLOCK_WAIT).any(|_| done());
    RCC.cr().modify(|w| w.set_hsion(true));
    if !wait(|| RCC.cr().read().hsirdy()) {
        return false;
    }
    // The prescalers last, so that no bus runs too fast on the way.
    RCC.cfgr().modify(|w| w.set_sw(Sw::HSI));
    if !wait(|| RCC.cfgr().read().sws() == Sw::HSI) {
        return false;
    }
    RCC.cfgr().write_value(regs::Cfgr(0));
    RCC.cr().modify(|w| {
        w.set_pllon(false);
        w.set_csson(false);
        w.set_hseon(false);
    });
    wait(|| !RCC.cr().read().pllrdy())
}

// The loaders jump through a table of their file, with interrupts on. Packing puts it
// together from these: it only ever masks, until the runtime has its own.
#[cfg(all(feature = "f412", not(feature = "uni")))]
core::arch::global_asm!(
    ".section .text.__early,\"ax\",%progbits",
    ".global __early_reset",
    ".type __early_reset,%function",
    ".thumb_func",
    "__early_reset:",
    "cpsid i",
    "b.w Reset",
    ".global __early_mask",
    ".type __early_mask,%function",
    ".thumb_func",
    "__early_mask:",
    "cpsid i",
    "bx lr",
);

/// The independent watchdog's flag in `RCC_CSR`.
const WATCHDOG_RESET: u32 = 1 << 29;

/// Every block of this part that a firmware of this board uses, in the
/// peripheral reset registers.
/// Not the backup registers' block: they keep the notes of the last run.
#[cfg(not(feature = "f412"))]
const APB1_BLOCKS: u32 = 0x107e_c83f;
/// Not GPIOC: PC8 stays high from the loader on.
#[cfg(not(feature = "f412"))]
const APB2_BLOCKS: u32 = 0x0000_ffed;

/// PC8 most likely feeds the Wi-Fi module: low even for a moment, it starts
/// again. Drive it before anything else, and put the other pins of the port
/// back to inputs, as their reset does.
#[cfg(not(feature = "f412"))]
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
const LINES: usize = if cfg!(feature = "f412") { 4 } else { 2 };

/// Put back to reset what the stage before may have left running: SysTick and the
/// interrupts, on the 4 Pro also the clock, DMA channels and the peripherals. On the
/// others it is not established which of their pins the Wi-Fi module depends on. The
/// watchdog cannot be stopped. False: the core is not on its internal oscillator.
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
    #[cfg(not(feature = "f412"))]
    if identify::kind() == Kind::Vb4 && !reset_peripherals() {
        return false;
    }
    #[cfg(feature = "f412")]
    if identify::kind() != Kind::Meb1 {
        reset_peripherals();
    }
    // SAFETY: as above; pending PendSV and SysTick go too.
    unsafe {
        nvic.icpr.iter().take(LINES).for_each(|r| r.write(u32::MAX));
        (*SCB::PTR).icsr.write(1 << 27 | 1 << 25);
    }
    true
}

#[cfg(not(feature = "f412"))]
fn reset_peripherals() -> bool {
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
    true
}

#[cfg(not(feature = "f412"))]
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
    let clocks = RCC.apb1enr().read();
    let clocked = match identify::kind() {
        Kind::Meb1 => clocks.tim3en(),
        Kind::Vb4 => clocks.tim4en(),
        _ => clocks.tim2en(),
    };
    if clocked {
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

pub(super) fn halt() -> ! {
    cortex_m::interrupt::disable();
    loop {
        stop_fan();
        // Once started it cannot be stopped, and its reset would end the halt.
        feed_watchdog();
        cortex_m::asm::delay(10_000);
    }
}

/// Register 15: the motor of the 3H is latched, which only its panel clears. A power cycle
/// does as well.
const LATCH: usize = 14;

/// Keep the motor's latch over a restart, or let it go.
pub fn note_latch(latched: bool) {
    if was_latched() != latched {
        keep(LATCH, u16::from(latched) * 0x4E07);
    }
}

/// Whether the motor was latched before this start.
#[must_use]
pub fn was_latched() -> bool {
    kept(LATCH) == 0x4E07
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

/// Start the 3 s watchdog.
fn start_watchdog() {
    IWDG.kr().write(|w| w.set_key(pac::iwdg::vals::Key::ENABLE));
    IWDG.pr()
        .write(|w| w.set_pr(pac::iwdg::vals::Pr::DIVIDE_BY32));
    IWDG.rlr().write(|w| w.set_rl(WATCHDOG_RELOAD));
    IWDG.kr().write(|w| w.set_key(pac::iwdg::vals::Key::START));
    feed_watchdog();
}

/// Give each step half a minute from here on. The clock is not exact: 20 to 60 s.
#[cfg(feature = "f412")]
pub(super) fn slow_watchdog() {
    IWDG.kr().write(|w| w.set_key(pac::iwdg::vals::Key::ENABLE));
    IWDG.pr()
        .write(|w| w.set_pr(pac::iwdg::vals::Pr::DIVIDE_BY256));
    IWDG.rlr().write(|w| w.set_rl(4000));
    feed_watchdog();
}

/// Restart the watchdog's 3 s.
pub fn feed_watchdog() {
    IWDG.kr().write(|w| w.set_key(pac::iwdg::vals::Key::RESET));
}
