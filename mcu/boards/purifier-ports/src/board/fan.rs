//! Only the fan command line is driven. Auxiliary rails, brakes and high-voltage
//! functions are intentionally left alone for these emulator targets.
use embassy_stm32::{pac, peripherals, timer::simple_pwm::SimplePwm};
use purifier_core::fan::{Divider, FanDrive, FanHw, Level, RpmTimer, StopPolicy};

#[cfg(feature = "mb5")]
use {pac::TIM2 as TIMER, peripherals::TIM2 as Timer, purifier_profiles::motor::MB5 as MOTOR};
#[cfg(feature = "za1")]
use {pac::TIM2 as TIMER, peripherals::TIM2 as Timer, purifier_profiles::motor::ZA1 as MOTOR};
#[cfg(feature = "meb1")]
use {pac::TIM3 as TIMER, peripherals::TIM3 as Timer, purifier_profiles::motor::MEB1 as MOTOR};
#[cfg(feature = "vb4")]
use {pac::TIM4 as TIMER, peripherals::TIM4 as Timer, purifier_profiles::motor::VB4 as MOTOR};

// PAC channel indices start at zero.
const CHANNEL: usize = if cfg!(feature = "vb4") { 2 } else { 1 };

pub(super) struct Fan {
    _pwm: SimplePwm<'static, Timer>,
}
pub(super) type Motor = FanDrive<Fan, RpmTimer>;

pub(super) fn new(pwm: SimplePwm<'static, Timer>) -> Motor {
    TIMER
        .ccer()
        .modify(|w| w.set_ccp(CHANNEL, MOTOR.active_low));
    FanDrive::new(Fan { _pwm: pwm }, StopPolicy::ClockOnly, MOTOR.codec)
}

impl FanHw for Fan {
    fn clock_stop(&mut self) {
        emergency_stop();
    }

    fn clock_start(&mut self, d: Divider) {
        // Every selected codec is 16-bit. Write while the channel and
        // counter are disabled, then latch the complete pair together.
        TIMER.psc().write_value(d.psc);
        TIMER.arr().write(|w| w.set_arr(d.arr as u16));
        TIMER.ccr(CHANNEL).write(|w| w.set_ccr(d.ccr as u16));
        TIMER.egr().write(|w| w.set_ug(true));
        TIMER.ccer().modify(|w| w.set_cce(CHANNEL, true));
        TIMER.cr1().modify(|w| w.set_cen(true));
    }

    fn brake_drive(&mut self, _: Level) {}
}

/// Stop the fan command without waiting for locks, timers or interrupts.
/// A panic path must halt after this call. It does not update task state.
pub fn emergency_stop() {
    TIMER.ccer().modify(|w| w.set_cce(CHANNEL, false));
    TIMER.cr1().modify(|w| w.set_cen(false));
}
