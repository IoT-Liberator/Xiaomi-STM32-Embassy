//! Effective clocks are owned here. No writes to Embassy's private clock table.
pub mod timing;
#[cfg(feature = "hal")]
pub(crate) use crate::board::wiring::CLOCKS;
#[cfg(feature = "hal")]
use bus_config::Oscillator;
#[cfg(feature = "hal")]
use embassy_stm32 as hal;
#[cfg(feature = "hal")]
use hal::rcc::*;

#[cfg(feature = "hal")]
pub(crate) fn take() -> hal::Peripherals {
    let p = hal::init(config());
    // The F103 HAL cannot represent the extended IRC8 PLL multiplier.
    // Switch before any application code uses time or starts a transfer.
    #[cfg(not(stm32f4))]
    if matches!(CLOCKS.oscillator, Oscillator::Internal) {
        gd32_internal_pll();
    }
    p
}

#[cfg(feature = "hal")]
fn config() -> hal::Config {
    let mut c = hal::Config::default();
    let pll = CLOCKS.pll;
    c.rcc.apb1_pre = APBPrescaler::DIV2;
    if let Oscillator::Crystal(hz) = CLOCKS.oscillator {
        c.rcc.hse = Some(Hse {
            freq: hal::time::Hertz(hz),
            mode: HseMode::Oscillator,
        });
    }
    // The independent watchdog starts its oscillator regardless of RTC routing.
    c.enable_debug_during_sleep = false;
    c.rcc.ls = if CLOCKS.rtc_from_lsi {
        LsConfig::default_lsi()
    } else {
        LsConfig::off()
    };
    #[cfg(stm32f4)]
    {
        let (q, r) = CLOCKS.f412_auxiliary_dividers();
        c.rcc.pll_src = if c.rcc.hse.is_some() {
            PllSource::HSE
        } else {
            PllSource::HSI
        };
        c.rcc.pll = Some(Pll {
            prediv: PllPreDiv::from_bits(pll.prediv as u8),
            mul: PllMul::from_bits(pll.mul as u16),
            divp: Some(PllPDiv::from_bits((pll.div / 2 - 1) as u8)),
            divq: Some(PllQDiv::from_bits(q)),
            divr: Some(PllRDiv::from_bits(r)),
        });
        c.rcc.sys = Sysclk::PLL1_P;
    }
    #[cfg(not(stm32f4))]
    {
        c.swj = hal::gpio::SwjCfg::SwdOnly;
        if c.rcc.hse.is_some() {
            c.rcc.pll = Some(Pll {
                src: PllSource::HSE,
                prediv: PllPreDiv::from_bits((pll.prediv - 1) as u8),
                mul: PllMul::from_bits((pll.mul - 2) as u8),
            });
            c.rcc.sys = Sysclk::PLL1_P;
        }
    }
    c
}

#[cfg(all(feature = "hal", not(stm32f4)))]
fn gd32_internal_pll() {
    use crate::board::wiring::TIMEBASE;
    use crate::timing::irc_pll_config;
    use hal::pac::{PWR, RCC, timer::vals::Urs};

    // PMU_CTL LDOVS, HDEN, HDS. The F103 PAC has no names for the GD32 fields.
    const LDOVS: u32 = 3 << 14;
    const HDEN: u32 = 1 << 16;
    const HDS: u32 = 1 << 17;

    cortex_m::interrupt::free(|_| {
        // The monotonic timer belongs to Embassy. No alarm has been scheduled and no
        // timestamp has been exposed yet. Preserve ARR, compare and IRQ setup.
        TIMEBASE.cr1().modify(|w| w.set_cen(false));
        RCC.cr().modify(|w| w.set_pllon(false));
        while RCC.cr().read().pllrdy() {}
        PWR.cr().modify(|w| w.0 |= LDOVS);
        RCC.cfgr().write(|w| w.0 = irc_pll_config(CLOCKS));
        RCC.cr().modify(|w| w.set_pllon(true));
        while !RCC.cr().read().pllrdy() {}
        for enable in [HDEN, HDS] {
            PWR.cr().modify(|w| w.0 |= enable);
            while PWR.csr().read().0 & enable == 0 {}
        }
        RCC.cfgr().modify(|w| w.set_sw(Sysclk::PLL1_P));
        while RCC.cfgr().read().sws() != Sysclk::PLL1_P {}

        TIMEBASE.psc().write_value(CLOCKS.prescaler(1_000_000));
        TIMEBASE.cr1().modify(|w| w.set_urs(Urs::COUNTER_ONLY));
        TIMEBASE.egr().write(|w| w.set_ug(true));
        TIMEBASE.cr1().modify(|w| {
            w.set_urs(Urs::ANY_EVENT);
            w.set_cen(true);
        });
    });
}
