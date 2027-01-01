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
pub(crate) use channel;
