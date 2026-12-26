//! Buffered serial ports, display DMA and pin setup. I2C owns its own IRQ policy.
#[cfg(feature = "polled-io")]
use crate::board::wiring::{HOST_IRQ, HOST_UART};
use crate::clocks::CLOCKS;
use embassy_stm32::{self as hal, peripherals, spi, time::Hertz, usart};
#[cfg(feature = "polled-io")]
use embedded_io::{Read, ReadReady};
embassy_stm32::bind_interrupts!(pub(crate) struct UartIrqs {
    #[cfg(not(feature = "vb4"))]
    USART1 => usart::BufferedInterruptHandler<peripherals::USART1>;
    #[cfg(not(any(feature = "mb5",feature="mb3")))]
    USART2 => usart::BufferedInterruptHandler<peripherals::USART2>;
    #[cfg(not(any(feature = "meb1",feature="mb3")))]
    UART4 => usart::BufferedInterruptHandler<peripherals::UART4>;
    #[cfg(feature="mb3")]
    USART6 => usart::BufferedInterruptHandler<peripherals::USART6>;
});

// USART1 uses interrupt buffering. It never claims the SPI2 DMA channel.
embassy_stm32::bind_interrupts!(pub(crate) struct DisplayIrq {
    #[cfg(any(feature="meb1",feature="mb3"))]
    DMA1_STREAM4 => embassy_stm32::dma::InterruptHandler<peripherals::DMA1_CH4>;
    #[cfg(not(any(feature = "meb1",feature="mb3")))]
    DMA1_CHANNEL5 => embassy_stm32::dma::InterruptHandler<peripherals::DMA1_CH5>;
});

pub(crate) type Serial = usart::BufferedUart<'static>;

/// Let the interrupt of the host line look at its buffer.
#[cfg(feature = "polled-io")]
pub(crate) fn send() {
    cortex_m::peripheral::NVIC::pend(HOST_IRQ);
}

/// The last line to the host has left its buffer.
#[cfg(feature = "polled-io")]
pub(crate) fn sent() -> bool {
    let cr1 = HOST_UART.cr1().read();
    !cr1.txeie() && !cr1.tcie()
}

#[cfg(feature = "polled-io")]
pub(crate) fn byte(uart: &mut Serial) -> Option<u8> {
    if !uart.read_ready().ok()? {
        return None;
    }
    let mut dst = [0];
    (uart.read(&mut dst).ok()? == 1).then_some(dst[0])
}

pub(crate) fn serial_config(baud: u32) -> usart::Config {
    let mut c = usart::Config::default();
    c.baudrate = baud;
    c.data_bits = usart::DataBits::DataBits8;
    c.parity = usart::Parity::ParityNone;
    c.stop_bits = usart::StopBits::STOP1;
    c.eager_reads = Some(1);
    c
}

pub(crate) fn spi_config() -> spi::Config {
    let mut c = spi::Config::default();
    #[cfg(feature = "polled-io")]
    {
        c.gpio_speed = hal::gpio::Speed::Low;
    }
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
pub(crate) fn retime() {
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
#[cfg(feature = "polled-io")]
pub(crate) fn finish_pins() {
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
#[cfg(feature = "polled-io")]
pub(crate) fn finish_pins() {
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
