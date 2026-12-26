//! Fan command for every board. The wiring selects the timer and trigger.
//! `gated_timer.rs` generates the waveform and gates it on the supervisor deadline.
//! The drive remembers the last applied speed to avoid restarting a running fan.
#[cfg(not(feature = "ports"))]
pub use purifier_core::fan::WholeHz;
pub use purifier_core::fan::{Divider, FanDrive, FanHw};

#[cfg(feature = "hal")]
mod gated_timer;
#[cfg(feature = "hal")]
pub use gated_timer::emergency_stop;
#[cfg(feature = "hal")]
pub(crate) use gated_timer::new;

#[cfg(feature = "hal")]
pub(crate) type Motor = FanDrive<gated_timer::Fan, purifier_core::fan::RpmTimer>;

/// TIM5 kernel clock on the 3H (APB1 timers).
#[cfg(not(feature = "ports"))]
pub const FAN_TIMER_HZ: u32 = crate::clocks::APB1_TIMER_HZ;
