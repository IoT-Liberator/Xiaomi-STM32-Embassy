//! Clock adapter for the selected board. Device requirements come from
//! crates/drivers/timing.rs and the board lists the users of each bus.
#[cfg(feature = "hal")]
use super::CLOCKS;
#[cfg(feature = "hal")]
pub(crate) const BUSES: bus_config::Buses = crate::board::ACTIVE_TARGET.product().board.buses;

#[cfg(feature = "hal")]
pub(crate) const DISPLAY: bus_config::SpiPort = BUSES.spi.expect("SPI display has no bus");
#[cfg(feature = "hal")]
pub(crate) const SPI: bus_config::Spi = DISPLAY.resolve(CLOCKS);

/// GD32 RCU_CFG0 PLLMF[4:0] spans bit 27 and bits 21:18.
/// Code 14 and 15 both denote ×16. PPRE1=100 divides APB1 by two.
#[cfg(any(test, all(feature = "hal", not(stm32f4))))]
pub(crate) const fn irc_pll_config(timing: bus_config::Clocks) -> u32 {
    let mul = timing.pll.mul;
    let code = if mul <= 16 { mul - 2 } else { mul - 1 };
    ((code & 16) << 23) | ((code & 15) << 18) | (4 << 8)
}

#[cfg(test)]
mod tests {
    use super::*;
    use purifier_profiles::boards::{AC_M15_SC_B01, ZA1_BOARD};

    #[test]
    fn extended_irc_pll_uses_the_high_multiplier_bit() {
        assert_eq!(irc_pll_config(AC_M15_SC_B01.clocks), 0x0804_0400);
        assert_eq!(irc_pll_config(ZA1_BOARD.clocks), 0x0834_0400);
    }
}
