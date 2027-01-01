//! PWM outputs used by the indicator lights and buzzer. Channel indices are
//! zero-based in the PAC. Timer register types differ even for identical fields.

use embassy_stm32::pac::timer::regs;

/// Period and compare registers. The PAC gives those of the 32-bit timers as plain words.
pub(super) trait Word {
    fn put(&mut self, value: u32);
}
impl Word for u32 {
    fn put(&mut self, value: u32) {
        *self = value;
    }
}
impl Word for regs::ArrCore {
    fn put(&mut self, value: u32) {
        self.0 = value;
    }
}
impl Word for regs::Ccr1ch {
    fn put(&mut self, value: u32) {
        self.0 = value;
    }
}

// Dedicated outputs can start from cleared registers. Shared timers need a
// read-modify-write to preserve the channels that have already been routed.
macro_rules! channel {
    ($timer:expr, $channel:expr, $access:ident) => {
        $timer.ccmr_output($channel / 2).$access(|w| {
            w.set_ocm(
                $channel % 2,
                embassy_stm32::pac::timer::vals::Ocm::PWM_MODE1,
            );
        });
        $timer.ccer().$access(|w| w.set_cce($channel, true));
    };
}
pub(super) use channel;

/// Switch a group of pins in one alternate-function register to their timer
/// after it has started with zero duty. The 3H assigns these pins at task setup.
#[cfg(feature = "wiring-ac-m6-b01")]
pub(super) fn connect<const N: usize>(
    gpio: embassy_stm32::pac::gpio::Gpio,
    pins: [usize; N],
    af: u8,
) {
    use embassy_stm32::pac::gpio::vals::{Moder, Ot, Pupdr};
    gpio.otyper().modify(|w| {
        for pin in pins {
            w.set_ot(pin, Ot::PUSH_PULL);
        }
    });
    gpio.pupdr().modify(|w| {
        for pin in pins {
            w.set_pupdr(pin, Pupdr::FLOATING);
        }
    });
    gpio.afr(pins[0] / 8).modify(|w| {
        for pin in pins {
            w.set_afr(pin % 8, af);
        }
    });
    gpio.moder().modify(|w| {
        for pin in pins {
            w.set_moder(pin, Moder::ALTERNATE);
        }
    });
}
