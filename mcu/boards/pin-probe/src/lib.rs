//! Type-only peripheral routing checks. There is deliberately no firmware entry point.
#![no_std]
#![forbid(unsafe_code)]

#[cfg(any(feature = "meb1", feature = "mb5", feature = "vb4", feature = "za1"))]
use embassy_stm32::{i2c, peripherals::*, spi, timer::*, usart};

/// Elite uses TIM2 for backlighting, leaving TIM5 for the Embassy clock.
#[cfg(feature = "meb1")]
pub fn elite()
where
    PB6: usart::TxPin<USART1>,
    PB7: usart::RxPin<USART1>,
    PA3: usart::RxPin<USART2>,
    PA11: usart::TxPin<USART6>,
    PA12: usart::RxPin<USART6>,
    PB8: i2c::SclPin<I2C1>,
    PB9: i2c::SdaPin<I2C1>,
    PA8: i2c::SclPin<I2C3>,
    PC9: i2c::SdaPin<I2C3>,
    PB13: spi::SckPin<SPI2>,
    PB15: spi::MosiPin<SPI2>,
    PA9: TimerPin<TIM1, Ch2>,
    PA15: TimerPin<TIM2, Ch1>,
    PB10: TimerPin<TIM2, Ch3>,
    PB5: TimerPin<TIM3, Ch2>,
    PC7: TimerPin<TIM8, Ch2>,
    PC8: TimerPin<TIM8, Ch3>,
    PA7: TimerPin<TIM14, Ch1>,
{
}

#[cfg(any(feature = "mb5", feature = "vb4", feature = "za1"))]
mod gd {
    use super::*;
    fn uart<T: usart::Instance, A, Tx: usart::TxPin<T, A>, Rx: usart::RxPin<T, A>>() {}
    fn bus<T: i2c::Instance, A, Scl: i2c::SclPin<T, A>, Sda: i2c::SdaPin<T, A>>() {}
    fn display<T: spi::Instance, A, Sck: spi::SckPin<T, A>, Mosi: spi::MosiPin<T, A>>() {}

    /// Check shared OLED, serial, I2C and motor routing on the selected GD32 board.
    pub fn check() {
        display::<SPI2, _, PB13, PB15>();
        uart::<USART2, _, PA2, PA3>();
        uart::<UART4, _, PC10, PC11>();
        #[cfg(any(feature = "mb5", feature = "za1"))]
        {
            uart::<USART1, _, PA9, PA10>();
            bus::<I2C1, _, PB6, PB7>();
            fn motor()
            where
                PA1: TimerPin<TIM2, Ch2, embassy_stm32::gpio::AfioRemap<0>>,
            {
            }
            motor();
        }
        #[cfg(any(feature = "vb4", feature = "za1"))]
        bus::<I2C2, _, PB10, PB11>();
        #[cfg(feature = "vb4")]
        {
            uart::<UART5, _, PC12, PD2>();
            fn motor()
            where
                PB8: TimerPin<TIM4, Ch3, embassy_stm32::gpio::AfioRemapBool<false>>,
            {
            }
            motor();
        }
    }
}
#[cfg(any(feature = "mb5", feature = "vb4", feature = "za1"))]
pub use gd::check;
