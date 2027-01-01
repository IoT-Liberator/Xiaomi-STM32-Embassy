//! Buffered serial ports, display DMA and pin setup. I2C owns its own IRQ policy.
use crate::clocks::timing::{BUSES, DISPLAY, SPI};
use crate::{board::wiring::DisplaySpi, clocks::CLOCKS};
use embassy_stm32::{self as hal, peripherals, spi, time::Hertz, usart};
#[cfg(feature = "wiring-za1")]
use embedded_io::{Read, ReadReady};
pub(crate) type Serial = usart::BufferedUart<'static>;

#[cfg(feature = "wiring-za1")]
pub(crate) fn byte(uart: &mut Serial) -> Option<u8> {
    if !uart.read_ready().ok()? {
        return None;
    }
    let mut dst = [0];
    (uart.read(&mut dst).ok()? == 1).then_some(dst[0])
}

pub(crate) trait Controller {
    const NUMBER: u8;
}
impl Controller for peripherals::USART1 {
    const NUMBER: u8 = 1;
}
impl Controller for peripherals::USART2 {
    const NUMBER: u8 = 2;
}
#[cfg(not(stm32f4))]
impl Controller for peripherals::UART4 {
    const NUMBER: u8 = 4;
}
#[cfg(stm32f4)]
impl Controller for peripherals::USART6 {
    const NUMBER: u8 = 6;
}

pub(crate) fn serial_config<T: Controller + hal::PeripheralType>(
    _: &hal::Peri<'_, T>,
) -> usart::Config {
    // Even when the HAL writes BRR, check the board's actual clock domain.
    let baud = const {
        let port = BUSES.uart_port(T::NUMBER);
        let _ = port.resolve(CLOCKS);
        port.device.baud
    };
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
    use bus_config::SpiSlew;
    use hal::gpio::Speed;
    c.gpio_speed = const {
        match DISPLAY.pads.slew {
            SpiSlew::Medium => Speed::Medium,
            #[cfg(stm32f4)]
            SpiSlew::High => Speed::High,
            #[cfg(not(stm32f4))]
            SpiSlew::High => panic!("SPI GPIO has no high slew on this peripheral map"),
            SpiSlew::VeryHigh => Speed::VeryHigh,
        }
    };
    // Ask HAL for a divider, not an absolute rate in its old clock domain.
    let kernel = hal::rcc::frequency::<DisplaySpi>();
    c.frequency = Hertz(kernel.0 / SPI.divider);
    c.mode = match DISPLAY.device.mode {
        bus_config::SpiMode::Mode0 => spi::MODE_0,
        bus_config::SpiMode::Mode3 => spi::MODE_3,
    };
    c
}

/// GD32's internal PLL uses multipliers the F103 HAL cannot describe.
/// Keep the port disabled during the BRR update, before the first byte.
#[cfg(not(stm32f4))]
pub(crate) fn retime() {
    use hal::pac;
    if matches!(CLOCKS.oscillator, bus_config::Oscillator::Internal) {
        const DIVIDERS: [(u8, u16); BUSES.serial.len()] = {
            let mut ports = [(0, 0); BUSES.serial.len()];
            let mut i = 0;
            while i < ports.len() {
                let port = BUSES.serial[i];
                ports[i] = (port.instance, port.resolve(CLOCKS).brr);
                i += 1;
            }
            ports
        };
        for (instance, brr) in DIVIDERS {
            let uart = match instance {
                1 => pac::USART1,
                2 => pac::USART2,
                4 => pac::UART4,
                _ => panic!("missing GD32 UART register binding"),
            };
            uart.cr1().modify(|w| w.set_ue(false));
            uart.brr().write(|w| w.set_brr(brr));
            uart.cr1().modify(|w| w.set_ue(true));
        }
    }
}

/// Embassy defaults to medium-speed UART TX and a pull on SPI SCK.
/// Match each product's observed GPIO settings after the HAL claims the pins.
#[cfg(feature = "wiring-meb1")]
pub(crate) fn finish_pins() {
    use hal::pac::{
        GPIOA, GPIOB, GPIOC,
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
    // Retain both USART directions for Cubic exchanges. The original
    // controller selected the PA2 alternate function but disabled TE.
}

#[cfg(not(stm32f4))]
pub(crate) fn finish_pins() {
    use hal::pac::{AFIO, GPIOA, GPIOC, gpio::vals::Mode};
    // PA2 on 4 is reserved for its diagnostic UART.
    #[cfg(not(feature = "wiring-mb5"))]
    GPIOA.cr(0).modify(|w| w.set_mode(2, Mode::OUTPUT2MHZ));
    #[cfg(not(feature = "wiring-ac-m15-sc-b01"))]
    GPIOA.cr(1).modify(|w| {
        w.set_mode(
            1,
            if cfg!(feature = "wiring-za1") {
                Mode::OUTPUT50MHZ
            } else {
                Mode::OUTPUT2MHZ
            },
        )
    });
    GPIOC.cr(1).modify(|w| {
        w.set_mode(
            2,
            if cfg!(feature = "wiring-za1") {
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
