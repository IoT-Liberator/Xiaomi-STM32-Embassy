//! Three PWM channels with one shared air-quality indication.
use super::pwm;
use embassy_stm32::{Peri, pac, peripherals};

pub(super) const COUNTER_HZ: u32 = 7_000_000;
pub(super) const STEPS: u32 = COUNTER_HZ / 10_000;
pub(super) const PSC: u16 = (crate::clocks::CLOCKS.timer / COUNTER_HZ - 1) as u16;
const _: () = assert!(crate::clocks::CLOCKS.timer.is_multiple_of(COUNTER_HZ) && STEPS <= 0x1_0000);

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
