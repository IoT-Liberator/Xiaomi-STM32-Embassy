//! TIM8 channel 3 PWM on PC8; see the PC8 and TIM8 pin map rows.
use embassy_stm32::{Peri, peripherals};

const TIM8: usize = 0x4001_0400;
const GPIOC: usize = 0x4002_0800;
const RCC: usize = 0x4002_3800;
const PERIOD: u32 = crate::clocks::APB2_TIMER_HZ / crate::BUZZER_TONE_HZ;
const ARR: u32 = PERIOD - 1;
/// Compare value for a 50 % duty cycle (PINMAP row PC8).
const HALF: u32 = PERIOD / 2;
// The reload register of TIM8 is 16 bits wide and the prescaler stays at 1.
const _: () = assert!(PERIOD >= 2 && PERIOD <= 0x1_0000);

fn write(address: usize, value: u32) {
    // SAFETY: all callers use aligned peripheral registers on this MCU.
    unsafe { core::ptr::write_volatile(address as *mut u32, value) }
}
fn modify(address: usize, clear: u32, set: u32) {
    // SAFETY: all callers use aligned peripheral registers on this MCU.
    let value = unsafe { core::ptr::read_volatile(address as *const u32) };
    write(address, (value & !clear) | set);
}
/// Buzzer output; owns the timer and pin tokens.
pub struct Buzzer {
    _timer: Peri<'static, peripherals::TIM8>,
    _pin: Peri<'static, peripherals::PC8>,
}
impl Buzzer {
    /// Configure PC8 as AF3 push-pull and TIM8 CH3 as PWM mode 1.
    pub fn new(
        timer: Peri<'static, peripherals::TIM8>,
        pin: Peri<'static, peripherals::PC8>,
    ) -> Self {
        modify(RCC + 0x30, 0, 1 << 2);
        modify(RCC + 0x44, 0, 1 << 1);
        // The prescaler stays at 1: TIM8 counts at the APB2 timer clock.
        write(TIM8, 0);
        write(TIM8 + 0x0c, 0); // No timer interrupts.
        write(TIM8 + 0x28, 0);
        write(TIM8 + 0x2c, ARR);
        write(TIM8 + 0x3c, 0);
        write(TIM8 + 0x1c, 6 << 4); // OC3M=PWM1, OC3PE=0.
        write(TIM8 + 0x20, 1 << 8);
        write(TIM8 + 0x44, 1 << 15);
        write(TIM8 + 0x14, 1); // Load prescaler and auto-reload.
        write(TIM8, 1);
        modify(GPIOC + 0x04, 1 << 8, 0);
        modify(GPIOC + 0x0c, 3 << 16, 0);
        modify(GPIOC + 0x24, 15, 3);
        modify(GPIOC, 3 << 16, 2 << 16);
        Self {
            _timer: timer,
            _pin: pin,
        }
    }
    /// Drive a tone or actively drive the pin low.
    pub fn set(&mut self, on: bool) {
        write(TIM8 + 0x3c, if on { HALF } else { 0 });
    }
}
/// Immediately silence the buzzer, including before timer initialization.
#[inline(always)]
pub fn emergency_silence() {
    // SAFETY: CCR3 is an aligned peripheral register. An unclocked timer ignores this write.
    unsafe { core::ptr::write_volatile((TIM8 + 0x3c) as *mut u32, 0) }
}
