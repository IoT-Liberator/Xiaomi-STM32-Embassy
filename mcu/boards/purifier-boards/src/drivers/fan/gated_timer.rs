//! Program the selected PWM channel and keep its counter gated by the deadline timer.
use super::{Divider, FanDrive, FanHw, FanOutput};
use crate::board::wiring::{
    FAN_CHANNEL as CHANNEL, FAN_TIMER as TIMER, FAN_TRIGGER, FanPin, FanTimer, MOTOR,
};
use crate::drivers::pwm::Word;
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

pub(crate) fn new(timer: Peri<'static, FanTimer>, pin: Peri<'static, FanPin>) -> FanOutput {
    let config = embassy_stm32::timer::simple_pwm::PwmPinConfig {
        #[cfg(stm32f4)]
        pull: embassy_stm32::gpio::Pull::None,
        output_type: OutputType::PushPull,
        speed: crate::board::wiring::FAN_SLEW,
    };
    #[cfg(stm32f4)]
    let pin = PwmPin::new_with_config(pin, config);
    #[cfg(drive_remap = "value")]
    let pin = PwmPin::<_, _, embassy_stm32::gpio::AfioRemap<0>>::new_with_config(pin, config);
    #[cfg(drive_remap = "bit")]
    let pin =
        PwmPin::<_, _, embassy_stm32::gpio::AfioRemapBool<false>>::new_with_config(pin, config);

    let (ch2, ch3) = crate::board::wiring::fan_channels(pin);
    // SimplePwm starts the counter with the channel disabled. Choose a
    // nonzero rate whose period fits the HAL's 16-bit range even without
    // prescaling. Only clock_start latches a divider for an actual RPM.
    const MIN_HZ: u32 = crate::clocks::CLOCKS.timer.div_ceil(u16::MAX as u32);
    // A power of two lets the HAL convert the kernel rate to ticks by shifting.
    const SETUP_RATE: Hertz = Hertz(MIN_HZ.next_power_of_two());
    let pwm = SimplePwm::new(
        timer,
        None,
        ch2,
        ch3,
        None,
        SETUP_RATE,
        CountingMode::EdgeAlignedUp,
    );
    TIMER
        .ccer()
        .modify(|w| w.set_ccp(CHANNEL, crate::board::wiring::FAN_ACTIVE_LOW));
    // The trigger routes the deadline timer's running state to this counter.
    // Even masked interrupts cannot keep the output clock running past expiry.
    TIMER.smcr().write(|w| {
        w.set_ts(FAN_TRIGGER);
        w.set_sms(embassy_stm32::pac::timer::vals::Sms::GATED_MODE);
    });
    let fan = Fan { _pwm: pwm };
    FanDrive::new(fan, MOTOR.codec)
}

impl FanHw for Fan {
    fn clock_stop(&mut self) {
        stop_clock();
    }

    fn clock_start(&mut self, d: Divider) {
        // Write the complete divider while disabled, then latch it in one update.
        TIMER.psc().write_value(d.psc);
        // The RPM codec checks that both values fit the routed registers.
        TIMER.arr().write(|w| w.put(d.arr));
        TIMER.ccr(CHANNEL).write(|w| w.put(d.ccr));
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
    #[cfg(any(wired = "ionizer", wired = "plasma", wired = "uv"))]
    crate::drivers::air_treatment::off();
}

fn stop_clock() {
    TIMER.ccer().modify(|w| w.set_cce(CHANNEL, false));
    TIMER.cr1().modify(|w| w.set_cen(false));
}
