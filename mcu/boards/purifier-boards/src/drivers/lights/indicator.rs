//! Three PWM channels with one shared air-quality indication.
use super::pwm;
use crate::clocks::CLOCKS;
use embassy_stm32::{Peri, pac, peripherals};

// Nominal 700 steps per 10 kHz period. A changed timer clock may
// reduce duty resolution while preserving the carrier frequency.
pub(super) const PSC: u16 = CARRIER.0;
pub(super) const STEPS: u32 = CARRIER.1;
const CARRIER: (u16, u32) = CLOCKS.pwm(10_000, 700);

type Timers = (
    Peri<'static, peripherals::TIM3>,
    Peri<'static, peripherals::TIM13>,
    Peri<'static, peripherals::TIM14>,
);
type Pins = (
    Peri<'static, peripherals::PA6>,
    Peri<'static, peripherals::PA7>,
    Peri<'static, peripherals::PB0>,
);

/// Keep the timer and pin handles until shutdown.
pub(crate) struct Channels {
    pub(crate) _timers: Timers,
    pub(crate) _pins: Pins,
}

impl Channels {
    pub(super) fn connect(self) -> Self {
        pwm::connect(pac::GPIOA, [6, 7], 9);
        pwm::connect(pac::GPIOB, [0], 2);
        self
    }
}
