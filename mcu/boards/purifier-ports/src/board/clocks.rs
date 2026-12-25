//! Effective clocks are owned here. No writes to Embassy's private clock table.
use embassy_stm32::{self as hal, rcc::*};

use crate::timing::Timing;

/// The rates of the board.
pub(super) fn clocks() -> Timing {
    match super::identify::kind() {
        super::Kind::Mb3 => crate::timing::MB3,
        super::Kind::Meb1 => crate::timing::MEB1,
        super::Kind::Mb5 | super::Kind::Mb5a => crate::timing::MB5,
        super::Kind::Vb4 => crate::timing::VB4,
        super::Kind::Za1 => crate::timing::ZA1,
    }
}

pub(super) fn take() -> hal::Peripherals {
    let mut c = hal::Config::default();
    c.enable_debug_during_sleep = false;
    // What the start has already set, see `start::own_backup`: another choice here would
    // clear the backup registers.
    c.rcc.ls = LsConfig::default_lsi();
    c.rcc.apb1_pre = APBPrescaler::DIV2;

    #[cfg(feature = "f412")]
    {
        // 56 MHz on the 3H and 72 MHz on the others. Only the Elite is not known to have
        // a crystal.
        let kind = super::identify::kind();
        let elite = kind == super::Kind::Meb1;
        if !elite {
            c.rcc.hse = Some(Hse {
                freq: hal::time::Hertz(16_000_000),
                mode: HseMode::Oscillator,
            });
        }
        c.rcc.pll_src = if elite {
            PllSource::HSI
        } else {
            PllSource::HSE
        };
        let (prediv, mul) = if kind == super::Kind::Mb3 {
            (PllPreDiv::DIV8, PllMul::MUL56)
        } else {
            (PllPreDiv::DIV16, PllMul::MUL144)
        };
        c.rcc.pll = Some(Pll {
            prediv,
            mul,
            divp: Some(PllPDiv::DIV2),
            divq: Some(PllQDiv::DIV2),
            divr: Some(PllRDiv::DIV2),
        });
        c.rcc.sys = Sysclk::PLL1_P;
    }
    #[cfg(not(feature = "f412"))]
    {
        c.swj = hal::gpio::SwjCfg::SwdOnly;
    }
    #[cfg(not(feature = "f412"))]
    if super::identify::kind() == super::Kind::Mb5 {
        c.rcc.hse = Some(Hse {
            freq: hal::time::Hertz(16_000_000),
            mode: HseMode::Oscillator,
        });
        c.rcc.pll = Some(Pll {
            src: PllSource::HSE,
            prediv: PllPreDiv::DIV2,
            mul: PllMul::MUL9,
        });
        c.rcc.sys = Sysclk::PLL1_P;
    }

    let p = hal::init(c);
    #[cfg(feature = "uni")]
    {
        unsafe extern "Rust" {
            safe fn __uni_time(clock: u32);
        }
        hal::pac::RCC.apb1enr().modify(|w| w.set_tim5en(true));
        __uni_time(hal::rcc::frequency::<hal::peripherals::TIM5>().0);
        // SAFETY: the time's handler is in the table.
        unsafe { cortex_m::peripheral::NVIC::unmask(hal::interrupt::TIM5) };
    }
    // F103 cannot represent IRC8 / 2 * 18 or * 30. Bootstrap on HSI,
    // switch before any application code uses time, then install explicit
    // divisors for every affected peripheral in this module and in io.rs.
    #[cfg(not(feature = "f412"))]
    if super::identify::kind() != super::Kind::Mb5 {
        gd32_internal_pll();
    }
    p
}

#[cfg(not(feature = "f412"))]
fn gd32_internal_pll() {
    use crate::timing::irc_pll_config;
    use hal::pac::{PWR, RCC, TIM5, timer::vals::Urs};

    // PMU_CTL LDOVS, HDEN, HDS. The F103 PAC has no names for the GD32 fields.
    const LDOVS: u32 = 3 << 14;
    const HDEN: u32 = 1 << 16;
    const HDS: u32 = 1 << 17;

    cortex_m::interrupt::free(|_| {
        // TIM5 belongs to Embassy. No alarm has been scheduled and no
        // timestamp has been exposed yet. Preserve ARR, compare and IRQ setup.
        TIM5.cr1().modify(|w| w.set_cen(false));
        RCC.cr().modify(|w| w.set_pllon(false));
        while RCC.cr().read().pllrdy() {}
        PWR.cr().modify(|w| w.0 |= LDOVS);
        RCC.cfgr().write(|w| w.0 = irc_pll_config(clocks()));
        RCC.cr().modify(|w| w.set_pllon(true));
        while !RCC.cr().read().pllrdy() {}
        for enable in [HDEN, HDS] {
            PWR.cr().modify(|w| w.0 |= enable);
            while PWR.csr().read().0 & enable == 0 {}
        }
        RCC.cfgr().modify(|w| w.set_sw(Sysclk::PLL1_P));
        while RCC.cfgr().read().sws() != Sysclk::PLL1_P {}

        TIM5.psc().write_value(clocks().tim5_psc());
        TIM5.cr1().modify(|w| w.set_urs(Urs::COUNTER_ONLY));
        TIM5.egr().write(|w| w.set_ug(true));
        TIM5.cr1().modify(|w| {
            w.set_urs(Urs::ANY_EVENT);
            w.set_cen(true);
        });
    });
}
