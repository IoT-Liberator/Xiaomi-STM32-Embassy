//! HAL transports. Keep drivers private to avoid a later reconfiguration
//! using the F103 bootstrap frequencies on GD32 internal-PLL targets.
use super::clocks::CLOCKS;
use embassy_stm32::{self as hal, gpio::Speed, i2c, spi, time::Hertz, usart};
use embedded_io::{Read, ReadReady};

pub(super) type Serial = usart::BufferedUart<'static>;

/// Let the interrupt of the host line look at its buffer.
pub(super) fn send() {
    use embassy_stm32::interrupt;
    #[cfg(feature = "vb4")]
    let line = interrupt::UART4;
    #[cfg(any(feature = "meb1", feature = "mb5"))]
    let line = interrupt::USART1;
    #[cfg(feature = "za1")]
    let line = interrupt::USART2;
    cortex_m::peripheral::NVIC::pend(line);
}

/// The last line to the host has left its buffer.
pub(super) fn sent() -> bool {
    use embassy_stm32::pac;
    #[cfg(feature = "vb4")]
    let regs = pac::UART4;
    #[cfg(any(feature = "meb1", feature = "mb5"))]
    let regs = pac::USART1;
    #[cfg(feature = "za1")]
    let regs = pac::USART2;
    let cr1 = regs.cr1().read();
    !cr1.txeie() && !cr1.tcie()
}

pub(super) fn byte(uart: &mut Serial) -> Option<u8> {
    if !uart.read_ready().ok()? {
        return None;
    }
    let mut dst = [0];
    (uart.read(&mut dst).ok()? == 1).then_some(dst[0])
}

pub(super) fn serial_config(baud: u32) -> usart::Config {
    let mut c = usart::Config::default();
    c.baudrate = baud;
    c.eager_reads = Some(1);
    c
}

pub(super) fn i2c_config(hz: u32) -> i2c::Config {
    let mut c = i2c::Config::default();
    c.frequency = Hertz(hz);
    // Shared Ee24 reads 16-byte chunks and uses the 3H transfer budget.
    c.timeout = embassy_time::Duration::from_millis(5);
    c.gpio_speed = Speed::Low;
    #[cfg(feature = "meb1")]
    {
        c.scl_pullup = true;
        c.sda_pullup = true;
    }
    c
}

/// As on 3H, blocking I2C owns no IRQ handlers. The HAL enables EV and ER
/// on construction even for blocking buses, so mask those lines again.
pub(super) fn mask_blocking_i2c_irqs() {
    use cortex_m::peripheral::NVIC;
    use hal::interrupt;
    #[cfg(not(feature = "vb4"))]
    {
        NVIC::mask(interrupt::I2C1_EV);
        NVIC::mask(interrupt::I2C1_ER);
    }
    #[cfg(any(feature = "vb4", feature = "za1"))]
    {
        NVIC::mask(interrupt::I2C2_EV);
        NVIC::mask(interrupt::I2C2_ER);
    }
    #[cfg(feature = "meb1")]
    {
        NVIC::mask(interrupt::I2C3_EV);
        NVIC::mask(interrupt::I2C3_ER);
    }
}

pub(super) fn spi_config() -> spi::Config {
    let mut c = spi::Config::default();
    c.gpio_speed = Speed::Low;
    // Ask HAL for a divider, not an absolute rate in its old clock domain.
    let kernel = hal::rcc::frequency::<hal::peripherals::SPI2>();
    c.frequency = Hertz(kernel.0 / CLOCKS.spi_div);
    #[cfg(feature = "za1")]
    {
        c.mode = spi::MODE_3;
    }
    c
}

/// Recalibrate V1 I2C and USART at the actual GD32 rates before the first
/// transfer. F103 HAL timing only covers 2..=50 MHz and would compute
/// TRISE=61 at 60 MHz. No runtime frequency changes are supported.
#[cfg(any(feature = "vb4", feature = "za1"))]
pub(super) fn retime() {
    use hal::pac;
    fn uart(regs: pac::usart::Usart, apb2: bool, baud: u32) {
        regs.cr1().modify(|w| w.set_ue(false));
        regs.brr().write(|w| w.set_brr(CLOCKS.brr(apb2, baud)));
        regs.cr1().modify(|w| w.set_ue(true));
    }
    fn i2c(regs: pac::i2c::I2c) {
        let (freq, ccr, trise) = CLOCKS.standard_i2c();
        regs.cr1().modify(|w| w.set_pe(false));
        regs.cr2().modify(|w| w.set_freq(freq));
        regs.ccr().modify(|w| w.set_ccr(ccr));
        regs.trise().modify(|w| w.set_trise(trise));
        regs.cr1().modify(|w| w.set_pe(true));
    }
    i2c(pac::I2C2);
    #[cfg(feature = "vb4")]
    {
        uart(pac::UART4, false, 115_200);
        uart(pac::USART2, false, 9600);
    }
    #[cfg(feature = "za1")]
    {
        i2c(pac::I2C1);
        uart(pac::USART1, true, 9600);
        uart(pac::USART2, false, 115_200);
        uart(pac::UART4, false, 9600);
    }
}

/// Embassy defaults to medium-speed UART TX and a pull on SPI SCK.
/// Match each product's observed GPIO settings after the HAL claims the pins.
#[cfg(feature = "meb1")]
pub(super) fn finish_pins() {
    use hal::pac::{
        GPIOA, GPIOB, GPIOC, USART2,
        gpio::vals::{Ospeedr, Pupdr},
    };
    GPIOA.ospeedr().modify(|w| {
        w.set_ospeedr(2, Ospeedr::VERY_HIGH_SPEED);
        w.set_ospeedr(3, Ospeedr::VERY_HIGH_SPEED);
    });
    GPIOB.ospeedr().modify(|w| {
        w.set_ospeedr(6, Ospeedr::VERY_HIGH_SPEED);
        w.set_ospeedr(7, Ospeedr::VERY_HIGH_SPEED);
    });
    GPIOB.pupdr().modify(|w| {
        w.set_pupdr(12, Pupdr::PULL_UP);
        w.set_pupdr(13, Pupdr::FLOATING);
    });
    GPIOC.pupdr().modify(|w| w.set_pupdr(14, Pupdr::PULL_UP));
    // The Elite particulate sensor link only receives.
    USART2.cr1().modify(|w| w.set_te(false));
}

#[cfg(not(feature = "meb1"))]
pub(super) fn finish_pins() {
    use hal::pac::{AFIO, GPIOA, GPIOC, gpio::vals::Mode};
    // PA2 on 4 is reserved for its diagnostic UART.
    #[cfg(not(feature = "mb5"))]
    GPIOA.cr(0).modify(|w| w.set_mode(2, Mode::OUTPUT2MHZ));
    #[cfg(not(feature = "vb4"))]
    GPIOA.cr(1).modify(|w| {
        w.set_mode(
            1,
            if cfg!(feature = "za1") {
                Mode::OUTPUT50MHZ
            } else {
                Mode::OUTPUT2MHZ
            },
        )
    });
    GPIOC.cr(1).modify(|w| {
        w.set_mode(
            2,
            if cfg!(feature = "za1") {
                Mode::OUTPUT50MHZ
            } else {
                Mode::OUTPUT2MHZ
            },
        )
    });
    // Subsequent F1 remaps can write reserved SWJ_CFG bits. Return to
    // SWD-only, freeing PB4 for the application.
    AFIO.mapr()
        .modify(|w| w.set_swj_cfg(hal::gpio::SwjCfg::SwdOnly.into()));
}
