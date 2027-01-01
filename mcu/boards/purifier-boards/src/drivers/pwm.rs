//! PWM outputs used by the indicator lights and buzzer. Channel indices are
//! zero-based in the PAC. Timer register types differ even for identical fields.

use embassy_stm32::pac::timer::regs;

/// Period and compare registers. The PAC gives those of the 32-bit timers as plain words.
pub(crate) trait Word {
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

// Set an active-high output without changing other channels on this timer.
// With PWM mode 1, zero compare must drive low even after a loader handoff.
macro_rules! channel {
    ($timer:expr, $channel:expr) => {
        $timer.ccmr_output($channel / 2).modify(|w| {
            w.set_ocm(
                $channel % 2,
                embassy_stm32::pac::timer::vals::Ocm::PWM_MODE1,
            );
        });
        $timer.ccer().modify(|w| {
            w.set_ccp($channel, false);
            w.set_cce($channel, true);
        });
    };
}
pub(crate) use channel;
