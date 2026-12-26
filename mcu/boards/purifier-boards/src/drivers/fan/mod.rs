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

#[cfg(feature = "ports")]
pub(crate) type Motor = FanDrive<gated_timer::Fan, purifier_core::fan::RpmTimer>;

/// TIM5 kernel clock on the 3H (APB1 timers).
#[cfg(not(feature = "ports"))]
pub const FAN_TIMER_HZ: u32 = crate::clocks::APB1_TIMER_HZ;

/// The 3H receives whole Hz from its supervisor adapter and uses a 32-bit timer.
#[cfg(feature = "mb3")]
pub struct FanClock {
    drive: FanDrive<gated_timer::Fan, WholeHz<FAN_TIMER_HZ>>,
}

#[cfg(feature = "mb3")]
pub(crate) type Motor = FanClock;

#[cfg(feature = "mb3")]
impl FanClock {
    /// Configure PA1 AF2 and take exclusive ownership of TIM5.
    pub fn new(
        timer: embassy_stm32::Peri<'static, embassy_stm32::peripherals::TIM5>,
        pin: embassy_stm32::Peri<'static, embassy_stm32::peripherals::PA1>,
    ) -> Self {
        new(timer, pin)
    }

    /// Serialize the final contact check and timer writes with the door interrupt.
    pub fn apply(&mut self, drive: purifier_core::Drive) -> purifier_core::Drive {
        critical_section::with(|_| {
            self.drive.apply(if crate::drivers::contacts::inhibited() {
                purifier_core::Drive::Stop
            } else {
                drive
            })
        })
    }
}
