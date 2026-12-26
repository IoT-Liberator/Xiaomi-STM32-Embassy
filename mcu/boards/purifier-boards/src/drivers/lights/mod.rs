//! Indicator and key lights. The channel list for each board below drives
//! both timer setup and duty updates. The 3H task selects a single indicator
//! (indicator.rs). Other callers supply all channel levels together.
use super::pwm;
use embassy_stm32::pac::{self, RCC, timer::regs};

#[cfg(feature = "mb3")]
mod indicator;
#[cfg(feature = "mb3")]
pub use indicator::AqiLeds;

/// Maximum number of independent light levels in an update.
#[cfg(feature = "polled-io")]
pub(crate) const LAMPS: usize = 5;
#[cfg(feature = "mb3")]
const LAMPS: usize = 3;

// The original 3H uses a 7 MHz counter and 10 kHz PWM. Its duty formula
// scales by the reload value (699), while the other boards scale by 1000.
#[cfg(feature = "mb3")]
const STEPS: u32 = indicator::COUNTER_HZ / 10_000;
#[cfg(feature = "polled-io")]
const STEPS: u32 = 1000;
const FULL: u32 = if cfg!(feature = "mb3") {
    STEPS - 1
} else {
    STEPS
};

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

// The PAC exposes a different register type for each timer class.
// Indices on the left are zero-based PAC channels, those on the right
// select the corresponding brightness in the panel update.
macro_rules! channels {
    ($($timer:ident($psc:expr) [$($channel:literal => $lamp:literal),+] $(, $main:ident)?;)+) => {
        fn configure() {
            $(
                let timer = pac::$timer;
                #[cfg(feature = "mb3")]
                {
                    timer.cr1().write(|_| {});
                    timer.dier().write(|_| {});
                }
                timer.psc().write_value($psc);
                timer.arr().write(|w| w.put(STEPS - 1));
                $(
                    #[cfg(feature = "mb3")]
                    { pwm::channel!(timer, $channel, write); }
                    #[cfg(feature = "polled-io")]
                    { pwm::channel!(timer, $channel, modify); }
                )+
                $(timer.bdtr().modify(|w| w.$main(true));)?
                timer.egr().write(|w| w.set_ug(true));
                #[cfg(feature = "mb3")]
                timer.cr1().write(|w| w.set_cen(true));
                #[cfg(feature = "polled-io")]
                timer.cr1().modify(|w| w.set_cen(true));
            )+
        }

        fn apply(lamps: [u8; LAMPS]) {
            $($(
                pac::$timer.ccr($channel).write(|w| {
                    w.put(FULL * u32::from(lamps[$lamp].min(100)) / 100);
                });
            )+)+
        }
    };
}

// Green on PA6, orange on PA7, red on PB0.
#[cfg(feature = "mb3")]
channels! {
    TIM13(indicator::PSC) [0 => 0];
    TIM14(indicator::PSC) [0 => 1];
    TIM3(indicator::PSC) [2 => 2];
}
// PA9, PC7 and PC8 at 100 Hz, the keys on PA15 and PB10 at 200 Hz.
#[cfg(feature = "meb1")]
channels! {
    TIM1(719) [1 => 0], set_moe;
    TIM8(719) [1 => 1, 2 => 2], set_moe;
    TIM2(359) [0 => 3, 2 => 4];
}
// PA6 and PB0.
#[cfg(feature = "mb5")]
channels! { TIM3(71) [0 => 0, 2 => 1]; }
// PA10 and PA11.
#[cfg(feature = "vb4")]
channels! { TIM1(71) [2 => 0, 3 => 1], set_moe; }
// PA6, PA7 and PB0, the keys on PB1.
#[cfg(feature = "za1")]
channels! { TIM3(119) [0 => 0, 1 => 1, 2 => 2, 3 => 3]; }

fn enable_clocks() {
    #[cfg(feature = "mb3")]
    {
        RCC.apb1enr().modify(|w| {
            w.set_tim3en(true);
            w.set_tim13en(true);
            w.set_tim14en(true);
        });
        RCC.ahb1enr().modify(|w| {
            w.set_gpioaen(true);
            w.set_gpioben(true);
        });
    }
    #[cfg(feature = "meb1")]
    {
        RCC.apb2enr().modify(|w| {
            w.set_tim1en(true);
            w.set_tim8en(true);
        });
        RCC.apb1enr().modify(|w| w.set_tim2en(true));
    }
    #[cfg(any(feature = "mb5", feature = "za1"))]
    RCC.apb1enr().modify(|w| w.set_tim3en(true));
    #[cfg(feature = "vb4")]
    RCC.apb2enr().modify(|w| w.set_tim1en(true));
}

pub(crate) struct Light {
    shown: [u8; LAMPS],
}

impl Light {
    pub(crate) fn new() -> Self {
        enable_clocks();
        configure();
        let shown = [0; LAMPS];
        // Keep the three channels dark before connecting the 3H pins.
        #[cfg(feature = "mb3")]
        apply(shown);
        Self { shown }
    }

    pub(crate) fn show(&mut self, lamps: [u8; LAMPS]) {
        if self.shown != lamps {
            self.shown = lamps;
            apply(lamps);
        }
    }
}
