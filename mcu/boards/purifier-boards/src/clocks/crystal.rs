//! Clock tree of the AC-M6-B01 board, as the stock firmware configures it
//! (`docs/PINMAP_AC-M6-B01.md`, section 2).
//!
//! HSE crystal 16 MHz (inferred) → PLL M = 8, N = 56, P = 2, Q = 2 → SYSCLK 56 MHz;
//! AHB /1, APB1 /2 (28 MHz, timers 56 MHz), APB2 /1 (56 MHz, timers 56 MHz).

/// HSE crystal frequency.
pub const HSE_HZ: u32 = 16_000_000;
/// PLL input divider.
pub const PLL_M: u32 = 8;
/// PLL multiplier.
pub const PLL_N: u32 = 56;
/// PLL system-clock divider.
pub const PLL_P: u32 = 2;
/// PLL 48 MHz-domain divider; nothing on the board uses that output.
pub const PLL_Q: u32 = 2;
/// System and AHB clock.
pub const SYSCLK_HZ: u32 = HSE_HZ / PLL_M * PLL_N / PLL_P;
/// APB1 prescaler.
pub const APB1_DIV: u32 = 2;
/// APB1 peripheral clock (USART2, I2C1, I2C3, SPI2).
pub const PCLK1_HZ: u32 = SYSCLK_HZ / APB1_DIV;
/// APB2 peripheral clock (USART1, USART6).
pub const PCLK2_HZ: u32 = SYSCLK_HZ;
/// Timer kernel clock on APB1 (TIM2-5, TIM13, TIM14): twice PCLK1 because APB1 is divided.
pub const APB1_TIMER_HZ: u32 = PCLK1_HZ * 2;
/// Timer kernel clock on APB2 (TIM8): PCLK2 because APB2 is not divided.
pub const APB2_TIMER_HZ: u32 = PCLK2_HZ;

const _: () = assert!(SYSCLK_HZ == super::timing::MB3.sys);
// VCO input 1-2 MHz, VCO output 100-432 MHz (RM0402 §6.3.2).
const _: () = assert!(HSE_HZ / PLL_M >= 1_000_000 && HSE_HZ / PLL_M <= 2_000_000);
const _: () =
    assert!(HSE_HZ / PLL_M * PLL_N >= 100_000_000 && HSE_HZ / PLL_M * PLL_N <= 432_000_000);

/// HAL configuration for this clock tree.
#[cfg(feature = "hal")]
#[must_use]
pub fn config() -> embassy_stm32::Config {
    use embassy_stm32::rcc::{
        AHBPrescaler, APBPrescaler, Hse, HseMode, Pll, PllMul, PllPDiv, PllPreDiv, PllQDiv,
        PllSource, Sysclk,
    };
    use embassy_stm32::time::Hertz;
    let mut config = embassy_stm32::Config::default();
    config.rcc.hse = Some(Hse {
        freq: Hertz(HSE_HZ),
        mode: HseMode::Oscillator,
    });
    config.rcc.pll_src = PllSource::HSE;
    config.rcc.pll = Some(Pll {
        prediv: PllPreDiv::DIV8,
        mul: PllMul::MUL56,
        divp: Some(PllPDiv::DIV2),
        divq: Some(PllQDiv::DIV2),
        divr: None,
    });
    config.rcc.sys = Sysclk::PLL1_P;
    config.rcc.ahb_pre = AHBPrescaler::DIV1;
    config.rcc.apb1_pre = APBPrescaler::DIV2;
    config.rcc.apb2_pre = APBPrescaler::DIV1;
    config
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_derived_clocks_match_the_original_clock_tree() {
        assert_eq!(PCLK1_HZ, 28_000_000);
        assert_eq!(PCLK2_HZ, 56_000_000);
        assert_eq!(APB1_TIMER_HZ, 56_000_000);
        assert_eq!(APB2_TIMER_HZ, 56_000_000);
    }
}
