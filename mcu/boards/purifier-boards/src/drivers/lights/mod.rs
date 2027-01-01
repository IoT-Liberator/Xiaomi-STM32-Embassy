//! Timer channels for air-quality and key lights. Every panel publishes
//! up to five levels. Each timer below uses only its routed channels.
use super::pwm::{self, Word};
#[cfg(not(feature = "wiring-ac-m6-b01"))]
use crate::clocks::CLOCKS;
use embassy_stm32::pac::{self, RCC};

#[cfg(feature = "wiring-ac-m6-b01")]
mod indicator;
#[cfg(feature = "wiring-ac-m6-b01")]
pub(crate) use indicator::Channels;

// The dedicated TIM13/TIM14/TIM3 indicators start dark before connecting
// their pins. Other maps already route their channels in board/idle.rs.
const LAMPS: usize = 5;

// The PAC exposes a different register type for each timer class.
// Indices on the left are zero-based PAC channels, those on the right
// select the corresponding brightness in the panel update.
macro_rules! channels {
    (period: $steps:expr, full: $full:expr, access: $access:ident;
     $($timer:ident($psc:expr) [$($channel:literal => $lamp:literal),+] $(, $main:ident)?;)+) => {
        fn configure() {
            $(
                let timer = pac::$timer;
                #[cfg(feature = "wiring-ac-m6-b01")]
                {
                    timer.cr1().write(|_| {});
                    timer.dier().write(|_| {});
                }
                timer.psc().write_value($psc);
                timer.arr().write(|w| w.put($steps - 1));
                $(pwm::channel!(timer, $channel, $access);)+
                $(timer.bdtr().modify(|w| w.$main(true));)?
                timer.egr().write(|w| w.set_ug(true));
                timer.cr1().$access(|w| w.set_cen(true));
            )+
        }

        fn apply(lamps: [u8; LAMPS]) {
            $($(
                pac::$timer.ccr($channel).write(|w| {
                    w.put($full * u32::from(lamps[$lamp].min(100)) / 100);
                });
            )+)+
        }
    };
}

// Separate counters on PA6, PA7 and PB0. The selected counter gives 10 kHz
// PWM and the duty calculation scales by the reload value.
#[cfg(feature = "wiring-ac-m6-b01")]
channels! {
    period: indicator::STEPS, full: indicator::STEPS - 1, access: write;
    TIM13(indicator::PSC) [0 => 0];
    TIM14(indicator::PSC) [0 => 1];
    TIM3(indicator::PSC) [2 => 2];
}
// PA9, PC7 and PC8 at 100 Hz, the keys on PA15 and PB10 at 200 Hz.
#[cfg(feature = "wiring-meb1")]
channels! {
    period: 1000, full: 1000, access: modify;
    TIM1(CLOCKS.prescaler(100_000)) [1 => 0], set_moe;
    TIM8(CLOCKS.prescaler(100_000)) [1 => 1, 2 => 2], set_moe;
    TIM2(CLOCKS.prescaler(200_000)) [0 => 3, 2 => 4];
}
// PA6 and PB0.
#[cfg(feature = "wiring-mb5")]
channels! {
    period: 1000, full: 1000, access: modify;
    TIM3(CLOCKS.prescaler(1_000_000)) [0 => 0, 2 => 1];
}
// PA10 and PA11.
#[cfg(feature = "wiring-ac-m15-sc-b01")]
channels! {
    period: 1000, full: 1000, access: modify;
    TIM1(CLOCKS.prescaler(1_000_000)) [2 => 0, 3 => 1], set_moe;
}
// PA6, PA7 and PB0, the keys on PB1.
#[cfg(feature = "wiring-za1")]
channels! {
    period: 1000, full: 1000, access: modify;
    TIM3(CLOCKS.prescaler(1_000_000)) [0 => 0, 1 => 1, 2 => 2, 3 => 3];
}

fn enable_clocks() {
    #[cfg(feature = "wiring-ac-m6-b01")]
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
    #[cfg(feature = "wiring-meb1")]
    {
        RCC.apb2enr().modify(|w| {
            w.set_tim1en(true);
            w.set_tim8en(true);
        });
        RCC.apb1enr().modify(|w| w.set_tim2en(true));
    }
    #[cfg(any(feature = "wiring-mb5", feature = "wiring-za1"))]
    RCC.apb1enr().modify(|w| w.set_tim3en(true));
    #[cfg(feature = "wiring-ac-m15-sc-b01")]
    RCC.apb2enr().modify(|w| w.set_tim1en(true));
}

pub(crate) struct Light {
    #[cfg(feature = "wiring-ac-m6-b01")]
    _channels: indicator::Channels,
    shown: [u8; LAMPS],
}

impl Light {
    pub(crate) fn new(#[cfg(feature = "wiring-ac-m6-b01")] channels: indicator::Channels) -> Self {
        enable_clocks();
        configure();
        let shown = [0; LAMPS];
        // Keep the three channels dark before connecting the 3H pins.
        #[cfg(feature = "wiring-ac-m6-b01")]
        apply(shown);
        Self {
            #[cfg(feature = "wiring-ac-m6-b01")]
            _channels: channels.connect(),
            shown,
        }
    }

    pub(crate) fn show(&mut self, lamps: [u8; LAMPS]) {
        if self.shown != lamps {
            self.shown = lamps;
            apply(lamps);
        }
    }
}
