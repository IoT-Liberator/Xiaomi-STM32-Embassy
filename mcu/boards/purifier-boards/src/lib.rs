//! One pin map per board in board/, one peripheral setup in `purifier-boards/src/init.rs`.
//! - `board/`: pins, timers, buses and active levels. The 3C and 4 Lite
//!   pin maps describe routes exercised in simulation and require no HAL.
//! - drivers/: fan, contacts, lights, buzzer, watchdog and communication.
//! - clocks/: clock sources and divisors. boot/: reset records and loader protocols.
//! - resources/: handles passed to Embassy tasks or kept by the control loop.
//!
//! The host packer uses the slot layout without pulling in the HAL.
#![no_std]
#![deny(unsafe_code)]

mod board;
mod boot;
pub mod clocks;
mod drivers;
#[cfg(feature = "ports")]
mod init;
#[cfg(feature = "ports")]
mod resources;
#[cfg(not(feature = "polled-io"))]
mod settings;
#[cfg(all(test, not(feature = "polled-io")))]
mod tests;

pub use board::{
    BoardProfile, ClimateBus, I2cBus, KeyLayout, MB4, MB4A, PanelBus, Pin, RMB1,
    STOCK_APPLICATION_BASE, STOCK_SYSTEM_CLOCK_HZ, TimerOutput, UartPins,
};
pub use boot::*;
pub use clocks::timing;
#[cfg(feature = "oled")]
pub use drivers::display::{DisplayWiring, OledPanel};
#[cfg(feature = "hal")]
pub use drivers::fan::emergency_stop;
pub use drivers::supervisor_timer;
#[cfg(feature = "ports")]
pub use drivers::{
    Oled, TransferError, critical, deadline::start_motor_executor, debug_halt,
    supervisor_timer::SUPERVISOR_PERIOD_MS, watchdog,
};
#[cfg(feature = "mb3")]
pub use drivers::{
    buzzer, contacts::TouchInput, deadline::on_deadline_interrupt, i2c as bus, lights as aqi_led,
};
#[cfg(feature = "ports")]
pub use init::init;
#[cfg(feature = "ports")]
pub use resources::*;
#[cfg(not(feature = "polled-io"))]
pub use {purifier_profiles::whole_hz::*, settings::*};

/// Continuous closed samples needed before allowing a start.
pub const DOOR_CLOSE_STABLE_MS: core::num::NonZeroU32 = match core::num::NonZeroU32::new(50) {
    Some(value) => value,
    None => core::num::NonZeroU32::MIN,
};

/// Maximum gap between door samples during qualification.
pub const DOOR_MAX_SAMPLE_GAP_MS: core::num::NonZeroU32 = match core::num::NonZeroU32::new(20) {
    Some(value) => value,
    None => core::num::NonZeroU32::MIN,
};

/// Qualified particle recovery pulse duration in milliseconds. Dedicated
/// SET on 3H was measured. 4 and 4 Pro retain the existing line timing
/// including one control pass. A supply enable alone cannot authorize a pulse.
pub const fn particle_recovery_ms(board: purifier_profiles::Hardware) -> Option<u16> {
    use purifier_profiles::Hardware::*;
    match board {
        // The millisecond clock is truncated. Cover the partial first
        // tick so PA15 stays low for at least one full second.
        Mb3 => Some(1001),
        Mb5 | Vb4 => Some(1101),
        Meb1 | Za1 => None,
    }
}
