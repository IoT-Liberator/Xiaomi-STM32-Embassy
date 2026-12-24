//! Air-quality light: two channels of one timer at 999 Hz.
use embassy_stm32::pac::{RCC, timer::vals::Ocm};

#[cfg(feature = "vb4")]
use embassy_stm32::pac::TIM1 as TIMER;
#[cfg(feature = "mb5")]
use embassy_stm32::pac::TIM3 as TIMER;

/// PA10 and PA11 on the 4 Pro, PA6 and PB0 on the 4. The colours are inferred.
const GREEN: usize = if cfg!(feature = "vb4") { 2 } else { 0 };
const RED: usize = if cfg!(feature = "vb4") { 3 } else { 2 };

pub(super) struct Light {
    shown: (u8, u8),
}

impl Light {
    /// The pins already carry the timer.
    pub(super) fn new() -> Self {
        #[cfg(feature = "vb4")]
        RCC.apb2enr().modify(|w| w.set_tim1en(true));
        #[cfg(feature = "mb5")]
        RCC.apb1enr().modify(|w| w.set_tim3en(true));
        TIMER.psc().write_value(71); // 1 MHz
        TIMER.arr().write(|w| w.set_arr(1000));
        for n in [GREEN, RED] {
            TIMER
                .ccmr_output(n / 2)
                .modify(|w| w.set_ocm(n % 2, Ocm::PWM_MODE1));
            TIMER.ccer().modify(|w| w.set_cce(n, true));
        }
        #[cfg(feature = "vb4")]
        TIMER.bdtr().modify(|w| w.set_moe(true));
        TIMER.egr().write(|w| w.set_ug(true));
        TIMER.cr1().modify(|w| w.set_cen(true));
        Self { shown: (0, 0) }
    }

    /// Duties in percent.
    pub(super) fn show(&mut self, duty: (u8, u8)) {
        if duty == self.shown {
            return;
        }
        self.shown = duty;
        for (n, pct) in [(GREEN, duty.0), (RED, duty.1)] {
            TIMER
                .ccr(n)
                .write(|w| w.set_ccr(u16::from(pct.min(100)) * 10));
        }
    }
}
