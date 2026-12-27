//! The 3H task owns three PWM outputs and presents one air-quality band at a time.
use super::{LAMPS, Light, pwm};
use embassy_stm32::{Peri, pac, peripherals};

pub(super) const COUNTER_HZ: u32 = 7_000_000;
pub(super) const PSC: u16 = (crate::clocks::APB1_TIMER_HZ / COUNTER_HZ - 1) as u16;
const _: () =
    assert!(crate::clocks::APB1_TIMER_HZ.is_multiple_of(COUNTER_HZ) && super::STEPS <= 0x1_0000);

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

/// Air-quality indicator, retaining its timers and pins.
pub struct AqiLeds {
    _timers: Timers,
    _pins: Pins,
    lights: Light,
}

impl AqiLeds {
    /// Start all timers dark before connecting the pins to their outputs.
    pub fn new(timers: Timers, pins: Pins) -> Self {
        let lights = Light::new();
        pwm::connect(pac::GPIOA, [6, 7], 9);
        pwm::connect(pac::GPIOB, [0], 2);
        Self {
            _timers: timers,
            _pins: pins,
            lights,
        }
    }

    /// Show green (0), orange (1) or red (2). None turns all three off.
    pub fn show(&mut self, led: Option<u8>, duty_pct: u8) {
        let mut lamps = [0; LAMPS];
        if let Some(level) = led.and_then(|index| lamps.get_mut(usize::from(index))) {
            *level = duty_pct;
        }
        self.lights.show(lamps);
    }
}
