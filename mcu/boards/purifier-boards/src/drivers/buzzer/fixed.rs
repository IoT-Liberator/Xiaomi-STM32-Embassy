//! Fixed tone on PC8. Leave TIM8 running so the task only changes duty.
use super::{COUNTER_HZ, TIMER, configure, output, pwm};
use embassy_stm32::{Peri, pac, peripherals};

pub(super) const PERIOD: u32 = COUNTER_HZ / purifier_profiles::tone::KEY_CHIRP_HZ as u32;
const _: () = assert!(PERIOD >= 2 && PERIOD <= 0x1_0000);

/// Buzzer output owning the timer and pin.
pub struct Buzzer {
    _timer: Peri<'static, peripherals::TIM8>,
    _pin: Peri<'static, peripherals::PC8>,
}

impl Buzzer {
    /// Start the counter silently, then route the tone to PC8.
    pub fn new(
        timer: Peri<'static, peripherals::TIM8>,
        pin: Peri<'static, peripherals::PC8>,
    ) -> Self {
        pac::RCC.ahb1enr().modify(|w| w.set_gpiocen(true));
        configure();
        TIMER.egr().write(|w| w.set_ug(true));
        TIMER.cr1().write(|w| w.set_cen(true));
        pwm::connect(pac::GPIOC, [8], 3);
        Self {
            _timer: timer,
            _pin: pin,
        }
    }

    /// Drive a tone or actively drive the pin low.
    pub fn set(&mut self, on: bool) {
        output(PERIOD, on);
    }
}

/// Silence immediately. An unclocked timer ignores the compare write.
#[inline(always)]
pub(crate) fn silence() {
    output(PERIOD, false);
}
