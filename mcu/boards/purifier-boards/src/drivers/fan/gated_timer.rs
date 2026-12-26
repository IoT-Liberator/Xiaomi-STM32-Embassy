//! Program the selected PWM channel and keep its counter gated by the deadline timer.
//! The 3H uses TIM5 on PA1. PC2 stays an input because its role and polarity are unknown.
use super::{Divider, FanDrive, FanHw, Motor};
use crate::board::wiring::{
    FAN_CHANNEL as CHANNEL, FAN_TIMER as TIMER, FAN_TRIGGER, FanPin, FanTimer, MOTOR,
};
use embassy_stm32::{
    Peri,
    gpio::OutputType,
    time::Hertz,
    timer::{
        low_level::CountingMode,
        simple_pwm::{PwmPin, SimplePwm},
    },
};

pub(crate) struct Fan {
    _pwm: SimplePwm<'static, FanTimer>,
}

pub(crate) fn new(timer: Peri<'static, FanTimer>, pin: Peri<'static, FanPin>) -> Motor {
    // Preserve each output's startup slew rate and frequency until the first drive.
    #[cfg(feature = "mb3")]
    let pin = PwmPin::new(pin, OutputType::PushPull);
    #[cfg(feature = "ports")]
    let config = embassy_stm32::timer::simple_pwm::PwmPinConfig {
        #[cfg(feature = "meb1")]
        pull: embassy_stm32::gpio::Pull::None,
        output_type: OutputType::PushPull,
        speed: embassy_stm32::gpio::Speed::Low,
    };
    #[cfg(feature = "meb1")]
    let pin = PwmPin::new_with_config(pin, config);
    #[cfg(any(feature = "mb5", feature = "za1"))]
    let pin = PwmPin::<_, _, embassy_stm32::gpio::AfioRemap<0>>::new_with_config(pin, config);
    #[cfg(feature = "vb4")]
    let pin =
        PwmPin::<_, _, embassy_stm32::gpio::AfioRemapBool<false>>::new_with_config(pin, config);

    #[cfg(feature = "vb4")]
    let (ch2, ch3) = (None, Some(pin));
    #[cfg(not(feature = "vb4"))]
    let (ch2, ch3) = (Some(pin), None);
    let pwm = SimplePwm::new(
        timer,
        None,
        ch2,
        ch3,
        None,
        Hertz(if cfg!(feature = "mb3") { 1000 } else { 225 }),
        CountingMode::EdgeAlignedUp,
    );
    TIMER
        .ccer()
        .modify(|w| w.set_ccp(CHANNEL, MOTOR.active_low));
    // The trigger routes the deadline timer's running state to this counter.
    // Even masked interrupts cannot keep the output clock running past expiry.
    TIMER.smcr().write(|w| {
        w.set_ts(FAN_TRIGGER);
        w.set_sms(embassy_stm32::pac::timer::vals::Sms::GATED_MODE);
    });
    let fan = Fan { _pwm: pwm };
    #[cfg(feature = "mb3")]
    {
        super::FanClock {
            drive: FanDrive::new(fan, super::WholeHz),
        }
    }
    #[cfg(feature = "ports")]
    FanDrive::new(fan, MOTOR.codec)
}

impl FanHw for Fan {
    fn clock_stop(&mut self) {
        stop_clock();
    }

    fn clock_start(&mut self, d: Divider) {
        // Write the complete divider while disabled, then latch it in one update.
        TIMER.psc().write_value(d.psc);
        #[cfg(feature = "mb3")]
        {
            TIMER.arr().write_value(d.arr);
            TIMER.ccr(CHANNEL).write_value(d.ccr);
        }
        #[cfg(feature = "ports")]
        {
            // The profile's RPM codec has checked the period fits these registers.
            TIMER.arr().write(|w| w.set_arr(d.arr as u16));
            TIMER.ccr(CHANNEL).write(|w| w.set_ccr(d.ccr as u16));
        }
        TIMER.egr().write(|w| w.set_ug(true));
        TIMER.ccer().modify(|w| w.set_cce(CHANNEL, true));
        TIMER.cr1().modify(|w| w.set_cen(true));
    }
}

/// Stop immediately without waiting for locks or interrupts. A fault handler
/// must not resume the drive after this call. The door ISR latches the opening
/// so the supervisor learns of a stop even after a short pulse.
pub fn emergency_stop() {
    stop_clock();
    #[cfg(any(feature = "meb1", feature = "mb5", feature = "vb4"))]
    crate::drivers::air_treatment::off();
}

fn stop_clock() {
    TIMER.ccer().modify(|w| w.set_cce(CHANNEL, false));
    TIMER.cr1().modify(|w| w.set_cen(false));
}
