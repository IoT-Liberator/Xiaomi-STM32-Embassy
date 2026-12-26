//! Fan timer output. The public motor handle in `resources/motor.rs` checks
//! interlocks before calling `FanDrive::apply` in `crates/purifier-core/src/fan.rs`.
//! The board map selects the encoding in `crates/profiles/src/motor.rs`.
//! Here `gated_timer.rs` binds the codec and writes the timer registers.
#[cfg(not(feature = "polled-io"))]
pub use purifier_core::fan::WholeHz;
pub use purifier_core::fan::{Divider, FanDrive, FanHw};

#[cfg(feature = "hal")]
mod gated_timer;
#[cfg(feature = "hal")]
pub use gated_timer::emergency_stop;
#[cfg(feature = "hal")]
pub(crate) use gated_timer::new;

#[cfg(feature = "hal")]
pub(crate) type FanOutput = FanDrive<gated_timer::Fan, purifier_core::fan::RpmTimer>;

/// TIM5 kernel clock on the 3H (APB1 timers).
#[cfg(not(feature = "polled-io"))]
pub const FAN_TIMER_HZ: u32 = crate::clocks::APB1_TIMER_HZ;
