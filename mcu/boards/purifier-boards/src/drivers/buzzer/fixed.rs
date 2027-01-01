//! Fixed-pitch speaker wiring. TIM8 owns the tone duration.
use super::{COUNTER_HZ, pwm, sequence};
use embassy_stm32::{Peri, pac, peripherals};

pub(super) const PERIOD: u32 = COUNTER_HZ / purifier_profiles::tone::KEY_CHIRP_HZ as u32;
const _: () = assert!(PERIOD >= 2 && PERIOD <= 0x1_0000);

/// Buzzer output owning the timer and pin.
pub struct Buzzer {
    _timer: Peri<'static, peripherals::TIM8>,
    _pin: Peri<'static, peripherals::PC8>,
}

impl Buzzer {
    /// Configure the silent timer before routing the tone to PC8.
    pub fn new(
        timer: Peri<'static, peripherals::TIM8>,
        pin: Peri<'static, peripherals::PC8>,
    ) -> Self {
        pac::RCC.ahb1enr().modify(|w| w.set_gpiocen(true));
        sequence::init();
        pwm::connect(pac::GPIOC, [8], 3);
        Self {
            _timer: timer,
            _pin: pin,
        }
    }

    /// Play through the timer while retaining ownership of TIM8 and its pin.
    pub fn play(&mut self, notes: &'static [purifier_profiles::tone::Note]) {
        sequence::play(notes);
    }
}
