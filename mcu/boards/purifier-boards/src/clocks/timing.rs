//! Effective clock rates for all five pin maps. See clocks/mod.rs for setup.
//! The F103 HAL has no clock source
//! for the GD32 PLL extension, so drivers use these rates at the boundary.

/// Kernel frequencies in Hz and the panel SPI divider.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Timing {
    /// CPU, AHB and APB2.
    pub sys: u32,
    /// APB1 peripheral bus.
    pub apb1: u32,
    /// APB1 timer kernel.
    pub timer: u32,
    /// SPI2 divider of APB1.
    pub spi_div: u32,
}

impl Timing {
    /// APB1 runs at half the system clock, its timers at twice that.
    const fn new(sys: u32, spi_div: u32) -> Self {
        let apb1 = sys / 2;
        Self {
            sys,
            apb1,
            timer: apb1 * 2,
            spi_div,
        }
    }

    /// Prescaler for the 1 MHz Embassy tick.
    pub const fn tim5_psc(self) -> u16 {
        (self.timer / 1_000_000 - 1) as u16
    }

    /// USART BRR, oversampling by 16. USART1 is on APB2.
    pub const fn brr(self, usart1: bool, baud: u32) -> u16 {
        let clock = if usart1 { self.sys } else { self.apb1 };
        ((clock + baud / 2) / baud) as u16
    }

    /// I2C V1 FREQ, CCR and TRISE for 100 kHz. GD32 caps TRISE at 60.
    pub const fn standard_i2c(self) -> (u8, u16, u8) {
        let mhz = (self.apb1 / 1_000_000) as u8;
        let rise = if mhz >= 60 { 60 } else { mhz + 1 };
        (mhz, (self.apb1 / 200_000) as u16, rise)
    }
}

/// 3H HSE16 / 8 * 56 / 2.
pub const MB3: Timing = Timing::new(super::crystal::SYSCLK_HZ, 4);
/// Elite HSI16 / 16 * 144 / 2.
pub const MEB1: Timing = Timing::new(16_000_000 / 16 * 144 / 2, 16);
/// 4 HSE16 / 2 * 9.
pub const MB5: Timing = Timing::new(16_000_000 / 2 * 9, 32);
/// 4 Pro IRC8 / 2 * 18.
pub const VB4: Timing = Timing::new(8_000_000 / 2 * 18, 32);
/// Smartmi IRC8 / 2 * 30.
pub const ZA1: Timing = Timing::new(8_000_000 / 2 * 30, 64);

/// GD32 RCU_CFG0 PLLMF[4:0] is split across bit 27 and bits 21:18.
/// Both internal-source variants use the high range (multiply by code + 1).
#[cfg(any(test, feature = "vb4", feature = "za1"))]
pub(crate) const fn irc_pll_config(timing: Timing) -> u32 {
    let code = timing.sys / 4_000_000 - 1;
    ((code & 16) << 23) | ((code & 15) << 18) | (4 << 8)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_clocks_have_their_documented_rates() {
        for (clock, sys) in [
            (MB3, 56_000_000),
            (MEB1, 72_000_000),
            (MB5, 72_000_000),
            (VB4, 72_000_000),
            (ZA1, 120_000_000),
        ] {
            assert_eq!((clock.sys, clock.apb1, clock.timer), (sys, sys / 2, sys));
            assert_eq!(clock.timer / (u32::from(clock.tim5_psc()) + 1), 1_000_000);
        }
        assert_eq!(MB3.apb1 / MB3.spi_div, 7_000_000);
        assert_eq!(MEB1.apb1 / MEB1.spi_div, 2_250_000);
        assert_eq!(MB5.apb1 / MB5.spi_div, 1_125_000);
        assert_eq!(VB4.apb1 / VB4.spi_div, 1_125_000);
        assert_eq!(ZA1.apb1 / ZA1.spi_div, 937_500);
        assert_eq!(MB5.standard_i2c(), (36, 180, 37));
        assert_eq!(ZA1.standard_i2c(), (60, 300, 60));
        assert_eq!(irc_pll_config(VB4), 0x0804_0400);
        assert_eq!(irc_pll_config(ZA1), 0x0834_0400);
    }

    #[test]
    fn whole_hz_drive_uses_the_timer_clock_of_its_board() {
        use purifier_core::fan::RpmTimer;
        assert_eq!(
            purifier_profiles::wire::MB3.motor.codec,
            RpmTimer::WholeHz32 {
                timer_hz: MB3.timer
            }
        );
    }

    #[test]
    fn the_deadline_is_20_ms() {
        for board in [MB3, MEB1, MB5, VB4, ZA1] {
            let crate::drivers::supervisor_timer::Reload { psc, arr, .. } =
                crate::drivers::supervisor_timer::Reload::for_clock(board.timer).unwrap();
            assert_eq!(
                (u32::from(psc) + 1) * (u32::from(arr) + 1),
                board.timer / 1000 * 20
            );
        }
    }

    #[test]
    fn uart_divisors() {
        assert_eq!(MEB1.brr(true, 115_200), 625);
        assert_eq!(MB5.brr(true, 115_200), 625);
        assert_eq!(VB4.brr(false, 115_200), 313);
        assert_eq!(VB4.brr(false, 9600), 3750);
        assert_eq!(ZA1.brr(false, 115_200), 521);
        assert_eq!(ZA1.brr(false, 9600), 6250);
        assert_eq!(ZA1.brr(true, 9600), 12500);
    }
}
