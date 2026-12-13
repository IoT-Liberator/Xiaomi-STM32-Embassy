//! The three air-quality LEDs: PWM on PA6 (TIM13 CH1), PA7 (TIM14 CH1) and PB0 (TIM3 CH3), see
//! those PINMAP rows. v17 drives LED 0 on TIM13, LED 1 on TIM14 and LED 2 on TIM3 CH3 with
//! a 7 MHz counter, 10 kHz and the duty in percent (`0x0800C670`, `0x08014044`).
//! LED 0 (PA6) is green, LED 1 (PA7) orange and LED 2 (PB0) red (bench, 2026-12-04).
use embassy_stm32::{Peri, peripherals};

const TIM3: usize = 0x4000_0400;
const TIM13: usize = 0x4000_1C00;
const TIM14: usize = 0x4000_2000;
const GPIOA: usize = 0x4002_0000;
const GPIOB: usize = 0x4002_0400;
const RCC: usize = 0x4002_3800;
/// Counter clock and PWM frequency of v17.
const COUNTER_HZ: u32 = 7_000_000;
const PWM_HZ: u32 = 10_000;
const PSC: u32 = crate::clocks::APB1_TIMER_HZ / COUNTER_HZ - 1;
const ARR: u32 = COUNTER_HZ / PWM_HZ - 1;
const _: () = assert!(crate::clocks::APB1_TIMER_HZ.is_multiple_of(COUNTER_HZ) && ARR < 0x1_0000);

fn write(address: usize, value: u32) {
    // SAFETY: all callers use aligned peripheral registers on this MCU.
    unsafe { core::ptr::write_volatile(address as *mut u32, value) }
}
fn modify(address: usize, clear: u32, set: u32) {
    // SAFETY: all callers use aligned peripheral registers on this MCU.
    let value = unsafe { core::ptr::read_volatile(address as *const u32) };
    write(address, (value & !clear) | set);
}

/// Compare register of each LED: TIM13 CCR1, TIM14 CCR1, TIM3 CCR3.
const CCR: [usize; 3] = [TIM13 + 0x34, TIM14 + 0x34, TIM3 + 0x3c];

/// The LEDs; own the timers and pins.
pub struct AqiLeds {
    _timers: (
        Peri<'static, peripherals::TIM3>,
        Peri<'static, peripherals::TIM13>,
        Peri<'static, peripherals::TIM14>,
    ),
    _pins: (
        Peri<'static, peripherals::PA6>,
        Peri<'static, peripherals::PA7>,
        Peri<'static, peripherals::PB0>,
    ),
    lit: Option<(u8, u8)>,
}

impl AqiLeds {
    /// Configure the three timers for PWM mode 1, all LEDs off, and the pins as their outputs
    /// (PA6/PA7 AF9, PB0 AF2, push-pull).
    pub fn new(
        timers: (
            Peri<'static, peripherals::TIM3>,
            Peri<'static, peripherals::TIM13>,
            Peri<'static, peripherals::TIM14>,
        ),
        pins: (
            Peri<'static, peripherals::PA6>,
            Peri<'static, peripherals::PA7>,
            Peri<'static, peripherals::PB0>,
        ),
    ) -> Self {
        // APB1ENR: TIM3 (bit 1), TIM13 (bit 7), TIM14 (bit 8). AHB1ENR: GPIOA, GPIOB.
        modify(RCC + 0x40, 0, (1 << 1) | (1 << 7) | (1 << 8));
        modify(RCC + 0x30, 0, 0b11);
        for (timer, ccmr, ccer) in [
            (TIM13, (TIM13 + 0x18, 6 << 4), 1),
            (TIM14, (TIM14 + 0x18, 6 << 4), 1),
            (TIM3, (TIM3 + 0x1c, 6 << 4), 1 << 8),
        ] {
            write(timer, 0);
            write(timer + 0x0c, 0); // No timer interrupts.
            write(timer + 0x28, PSC);
            write(timer + 0x2c, ARR);
            let (ccmr_address, mode) = ccmr;
            write(ccmr_address, mode); // OCxM = PWM1, preload off.
            write(timer + 0x20, ccer);
            write(timer + 0x14, 1); // Load prescaler and auto-reload.
            write(timer, 1);
        }
        for ccr in CCR {
            write(ccr, 0);
        }
        // PA6, PA7: AF9; PB0: AF2. Push-pull, low speed, no pull.
        modify(GPIOA + 0x04, (1 << 6) | (1 << 7), 0);
        modify(GPIOA + 0x0c, (3 << 12) | (3 << 14), 0);
        modify(GPIOA + 0x20, (15 << 24) | (15 << 28), (9 << 24) | (9 << 28));
        modify(GPIOA, (3 << 12) | (3 << 14), (2 << 12) | (2 << 14));
        modify(GPIOB + 0x04, 1, 0);
        modify(GPIOB + 0x0c, 3, 0);
        modify(GPIOB + 0x20, 15, 2);
        modify(GPIOB, 3, 2);
        Self {
            _timers: timers,
            _pins: pins,
            lit: None,
        }
    }

    /// Light `led` (0..=2) at `duty_pct` percent and the other two off; `None` or a zero duty
    /// turns all off. Writes only on a change.
    pub fn show(&mut self, led: Option<u8>, duty_pct: u8) {
        let want = led.filter(|_| duty_pct > 0).map(|l| (l, duty_pct.min(100)));
        if want == self.lit {
            return;
        }
        self.lit = want;
        for (index, ccr) in (0u8..).zip(CCR) {
            let pulse = match want {
                Some((l, duty)) if l == index => ARR * u32::from(duty) / 100,
                _ => 0,
            };
            write(ccr, pulse);
        }
    }
}
