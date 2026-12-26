//! The independent watchdog. It turns a hang into a reset, also with all interrupts
//! masked. The fan has long stopped by then: the supervisor deadline gates its clock.
use embassy_stm32::pac::{
    IWDG,
    iwdg::vals::{Key, Pr},
};

/// 3 s of the 32 kHz slow clock divided by 32.
const RELOAD: u16 = 3000;

/// Start it. Nothing but a reset stops it again. It stands still while a debugger halts
/// the core.
pub fn start() {
    crate::debug_halt::freeze_supervisor_timers_on_halt();
    IWDG.kr().write(|w| w.set_key(Key::ENABLE));
    IWDG.pr().write(|w| w.set_pr(Pr::DIVIDE_BY32));
    IWDG.rlr().write(|w| w.set_rl(RELOAD));
    IWDG.kr().write(|w| w.set_key(Key::START));
    feed();
}

/// Allow another 3 s.
#[inline(always)]
pub fn feed() {
    IWDG.kr().write(|w| w.set_key(Key::RESET));
}
