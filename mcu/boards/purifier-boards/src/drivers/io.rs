//! Buffered serial ports, display DMA and pin setup. I2C owns its own IRQ policy.
use crate::clocks::{CLOCKS, timing::BUSES};
use embassy_stm32::{self as hal, peripherals, usart};
#[cfg(wired = "gestures_tx")]
use embedded_io::{Read, ReadReady};
pub(crate) type Serial = usart::BufferedUart<'static>;

#[cfg(wired = "gestures_tx")]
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
impl Controller for peripherals::USART3 {
    const NUMBER: u8 = 3;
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
                3 => pac::USART3,
                4 => pac::UART4,
                _ => panic!("missing GD32 UART register binding"),
            };
            uart.cr1().modify(|w| w.set_ue(false));
            uart.brr().write(|w| w.set_brr(brr));
            uart.cr1().modify(|w| w.set_ue(true));
        }
    }
}

/// GPIO identity taken before the HAL consumes the pin.
pub(crate) fn pin<P: hal::gpio::Pin>(
    p: &mut hal::Peri<'static, P>,
) -> (hal::pac::gpio::Gpio, usize) {
    (
        p.reborrow().into::<embassy_stm32::gpio::AnyPin>().block(),
        p.pin() as usize,
    )
}

/// Post-HAL electrical settings. The receiver on a GD32 is a floating input.
#[allow(dead_code)]
pub(crate) enum SerialPads {
    #[cfg(stm32f4)]
    TxMediumRxLowNoPull,
    #[cfg(stm32f4)]
    VeryHighBothNoPull,
    #[cfg(not(stm32f4))]
    Tx2MHzRxFloating,
    #[cfg(not(stm32f4))]
    Tx50MHzRxFloating,
}

impl SerialPads {
    pub(crate) fn apply(
        self,
        tx: (hal::pac::gpio::Gpio, usize),
        _rx: (hal::pac::gpio::Gpio, usize),
    ) {
        #[cfg(stm32f4)]
        if matches!(self, Self::VeryHighBothNoPull) {
            for (port, n) in [tx, _rx] {
                port.ospeedr().modify(|w| {
                    w.set_ospeedr(n, hal::pac::gpio::vals::Ospeedr::VERY_HIGH_SPEED);
                });
            }
        }
        #[cfg(not(stm32f4))]
        {
            use hal::pac::gpio::vals::Mode;
            let (port, n) = tx;
            let mode = match self {
                Self::Tx2MHzRxFloating => Mode::OUTPUT2MHZ,
                Self::Tx50MHzRxFloating => Mode::OUTPUT50MHZ,
            };
            port.cr(n / 8).modify(|w| w.set_mode(n % 8, mode));
        }
    }
}

#[cfg(not(stm32f4))]
pub(crate) fn restore_swd() {
    use hal::pac::AFIO;
    // Subsequent F1 remaps can write reserved SWJ_CFG bits. Return to
    // SWD-only, freeing PB4 for the application.
    AFIO.mapr()
        .modify(|w| w.set_swj_cfg(hal::gpio::SwjCfg::SwdOnly.into()));
}
