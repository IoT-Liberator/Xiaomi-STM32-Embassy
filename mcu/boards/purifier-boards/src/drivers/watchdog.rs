//! Independent reset if the application stops feeding the watchdog. The
//! supervisor timer gates the fan clock before this three-second timeout.
use embassy_stm32::pac::{
    IWDG,
    iwdg::vals::{Key, Pr},
};

// Both intervals use the independent oscillator. The extra count
// covers the first partially elapsed tick after arming.
const NORMAL: bus_config::Watchdog = crate::clocks::CLOCKS.watchdog(3000);
const RELOAD: u16 = (NORMAL.rlr + 1) as u16;
const _: () = assert!(RELOAD < 4096);

/// Start after the loader. Only a reset can stop the watchdog.
pub fn start() {
    // The slot boot arms the watchdog after resetting the peripherals.
    // Other boards arm it before cleanup and freeze timers in the executor.
    #[cfg(loader_entry = "call")]
    super::debug_halt::freeze_supervisor_timers_on_halt();
    IWDG.kr().write(|w| w.set_key(Key::ENABLE));
    IWDG.pr()
        .write(|w| w.set_pr(Pr::from_bits(NORMAL.pr as u8)));
    IWDG.rlr().write(|w| w.set_rl(RELOAD));
    IWDG.kr().write(|w| w.set_key(Key::START));
    feed();
}

/// Give the Elite time for the flash erases during an update. The slow
/// oscillator's tolerance puts the timeout between 20 and 60 seconds.
#[cfg(update_receiver = "application")]
pub(crate) fn extend_for_update() {
    IWDG.kr().write(|w| w.set_key(Key::ENABLE));
    const UPDATE: bus_config::Watchdog = crate::clocks::CLOCKS.watchdog(32_000);
    IWDG.pr()
        .write(|w| w.set_pr(Pr::from_bits(UPDATE.pr as u8)));
    IWDG.rlr().write(|w| w.set_rl((UPDATE.rlr + 1) as u16));
    feed();
}

/// Reload the counter for the configured interval.
pub fn feed() {
    IWDG.kr().write(|w| w.set_key(Key::RESET));
}
