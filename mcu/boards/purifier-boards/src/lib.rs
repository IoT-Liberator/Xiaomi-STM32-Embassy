//! One pin map per assembly in mcu/boards/purifier/, one peripheral setup in `purifier-boards/src/init.rs`.
//! - `board/`: HAL and register bindings for those routes. The 3C and 4 Lite
//!   pin maps describe routes exercised in simulation and require no HAL.
//! - drivers/: fan, contacts, lights, buzzer, watchdog and communication.
//!   drivers/io.rs applies the display SPI frequency resolved in crates/bus-config/src/spi.rs.
//! - clocks/: clock sources and divisors. boot/: reset records and loader protocols.
//! - resources/: handles passed to Embassy tasks or kept by the control loop.
//!
//! Host tools use the product and loader declarations directly.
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
#[cfg(all(test, not(feature = "hal")))]
mod tests;

#[cfg(mb4)]
pub use board::MB4;
#[cfg(mb4a)]
pub use board::MB4A;
#[cfg(rmb1)]
pub use board::RMB1;
pub use board::{
    BoardProfile, I2cPads, KeyLayout, KeyLine, PanelBus, Pin, STOCK_APPLICATION_BASE, SegmentPins,
    StandardI2c, TimerOutput, UartPins,
};
pub use boot::*;
pub use clocks::timing;
#[cfg(feature = "hal")]
pub use drivers::BUS_TIMEOUT_MS;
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
#[cfg(feature = "ports")]
pub use init::init;
#[cfg(feature = "ports")]
pub use resources::*;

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
pub const fn particle_recovery_ms(board: &purifier_profiles::boards::Board) -> Option<u16> {
    board.particle_control.recovery_ms()
}
