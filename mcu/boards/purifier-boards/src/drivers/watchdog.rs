//! Independent reset if the application stops feeding the watchdog. The
//! supervisor timer gates the fan clock before this three-second timeout.
use embassy_stm32::pac::{
    IWDG,
    iwdg::vals::{Key, Pr},
};

/// The STM32F412 slow clock is 32 kHz. The GD32 boards use 40 kHz.
const SLOW_HZ: u32 = if cfg!(any(loader_entry = "call", update_receiver = "application")) {
    32_000
} else {
    40_000
};
const RELOAD: u16 = (3 * SLOW_HZ / 32) as u16;

/// Start after the loader. Only a reset can stop the watchdog.
pub fn start() {
    // The slot boot arms the watchdog after resetting the peripherals.
    // Other boards arm it before cleanup and freeze timers in the executor.
    #[cfg(loader_entry = "call")]
    super::debug_halt::freeze_supervisor_timers_on_halt();
    IWDG.kr().write(|w| w.set_key(Key::ENABLE));
    IWDG.pr().write(|w| w.set_pr(Pr::DIVIDE_BY32));
    IWDG.rlr().write(|w| w.set_rl(RELOAD));
    IWDG.kr().write(|w| w.set_key(Key::START));
    feed();
}

/// Give the Elite time for the flash erases during an update. The slow
/// oscillator's tolerance puts the timeout between 20 and 60 seconds.
#[cfg(update_receiver = "application")]
pub(crate) fn extend_for_update() {
    IWDG.kr().write(|w| w.set_key(Key::ENABLE));
    IWDG.pr().write(|w| w.set_pr(Pr::DIVIDE_BY256));
    IWDG.rlr().write(|w| w.set_rl(4000));
    feed();
}

/// Reload the counter for the configured interval.
pub fn feed() {
    IWDG.kr().write(|w| w.set_key(Key::RESET));
}
