//! Lights beside the display: the colour of the air, on Elite and Smartmi also the keys.
//! Each is a timer channel. The pins already carry the timers.
use embassy_stm32::pac::{
    RCC,
    timer::{regs, vals::Ocm},
};

/// Channels of a board, at most.
pub(super) const LAMPS: usize = 5;

/// Steps of a period, so that a percent is ten of them.
const STEPS: u16 = 1000;

/// Period and compare registers. The PAC gives those of the 32-bit timers as plain words.
trait Word {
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

/// Set these channels of a timer up, dark. The advanced ones have an output switch.
macro_rules! set_up {
    ($timer:ident, $psc:expr, [$($channel:expr),*] $(, $main:ident)?) => {{
        let timer = embassy_stm32::pac::$timer;
        timer.psc().write_value($psc);
        timer.arr().write(|w| w.put(u32::from(STEPS - 1)));
        $(
            timer
                .ccmr_output($channel / 2)
                .modify(|w| w.set_ocm($channel % 2, Ocm::PWM_MODE1));
            timer.ccer().modify(|w| w.set_cce($channel, true));
        )*
        $(timer.bdtr().modify(|w| w.$main(true));)?
        timer.egr().write(|w| w.set_ug(true));
        timer.cr1().modify(|w| w.set_cen(true));
    }};
}

/// Duty in percent of a channel. A hundred is light without a gap.
macro_rules! lamp {
    ($timer:ident, $channel:expr, $percent:expr) => {
        embassy_stm32::pac::$timer
            .ccr($channel)
            .write(|w| w.put(u32::from($percent.min(100)) * u32::from(STEPS / 100)))
    };
}

pub(super) struct Light {
    shown: [u8; LAMPS],
}

impl Light {
    /// Dark.
    pub(super) fn new() -> Self {
        // PA10 and PA11, at 1 kHz.
        #[cfg(not(feature = "f412"))]
        if super::identify::kind() == super::Kind::Vb4 {
            RCC.apb2enr().modify(|w| w.set_tim1en(true));
            set_up!(TIM1, 71, [2, 3], set_moe);
        }
        // PA6 and PB0.
        if super::identify::kind() == super::Kind::Mb5
            || super::identify::kind() == super::Kind::Mb5a
        {
            RCC.apb1enr().modify(|w| w.set_tim3en(true));
            set_up!(TIM3, 71, [0, 2]);
        }
        // PA6, PA7 and PB0 at 9 kHz.
        #[cfg(feature = "f412")]
        if super::identify::kind() == super::Kind::Mb3 {
            RCC.apb1enr().modify(|w| w.set_tim3en(true));
            set_up!(TIM3, 5, [0, 1, 2]);
        }
        // PA9, PC7 and PC8 at 100 Hz, the keys on PA15 and PB10 at 200 Hz.
        #[cfg(feature = "f412")]
        if super::identify::kind() == super::Kind::Meb1 {
            RCC.apb2enr().modify(|w| {
                w.set_tim1en(true);
                w.set_tim8en(true);
            });
            RCC.apb1enr().modify(|w| w.set_tim2en(true));
            set_up!(TIM1, 719, [1], set_moe);
            set_up!(TIM8, 719, [1, 2], set_moe);
            set_up!(TIM2, 359, [0, 2]);
        }
        // PA6, PA7 and PB0, the keys on PB1.
        #[cfg(not(feature = "f412"))]
        if super::identify::kind() == super::Kind::Za1 {
            RCC.apb1enr().modify(|w| w.set_tim3en(true));
            set_up!(TIM3, 119, [0, 1, 2, 3]);
        }
        Self { shown: [0; LAMPS] }
    }

    /// Duties in percent, in the order above.
    pub(super) fn show(&mut self, lamps: [u8; LAMPS]) {
        if lamps == self.shown {
            return;
        }
        self.shown = lamps;
        let [a, b, c, d, e] = lamps;
        #[cfg(feature = "f412")]
        if super::identify::kind() == super::Kind::Mb3 {
            lamp!(TIM3, 0, a);
            lamp!(TIM3, 1, b);
            lamp!(TIM3, 2, c);
        }
        #[cfg(not(feature = "f412"))]
        if super::identify::kind() == super::Kind::Vb4 {
            lamp!(TIM1, 2, a);
            lamp!(TIM1, 3, b);
            let _ = (c, d, e);
        }
        if super::identify::kind() == super::Kind::Mb5
            || super::identify::kind() == super::Kind::Mb5a
        {
            lamp!(TIM3, 0, a);
            lamp!(TIM3, 2, b);
            let _ = (c, d, e);
        }
        #[cfg(feature = "f412")]
        if super::identify::kind() == super::Kind::Meb1 {
            lamp!(TIM1, 1, a);
            lamp!(TIM8, 1, b);
            lamp!(TIM8, 2, c);
            lamp!(TIM2, 0, d);
            lamp!(TIM2, 2, e);
        }
        #[cfg(not(feature = "f412"))]
        if super::identify::kind() == super::Kind::Za1 {
            lamp!(TIM3, 0, a);
            lamp!(TIM3, 1, b);
            lamp!(TIM3, 2, c);
            lamp!(TIM3, 3, d);
            let _ = e;
        }
    }
}
