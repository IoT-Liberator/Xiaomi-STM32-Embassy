//! Polled 8N1 transport for either the radio or a particle sensor.
//! The board supplies the UART instance, pins and baud rate for each link.
use super::{RCC, alternate_function, read, update, write};
use stm32f0_wiring::{STOCK_SYSTEM_CLOCK_HZ, UartPins};

const USART1: u32 = 0x4001_3800;
const USART2: u32 = 0x4000_4400;
const ISR: u32 = 0x1c;
const RDR: u32 = 0x24;
const TDR: u32 = 0x28;

pub struct Uart(u32);

impl Uart {
    pub fn start(pins: UartPins) -> Self {
        alternate_function(pins.tx, pins.alternate_function);
        alternate_function(pins.rx, pins.alternate_function);
        let (uart, enable, gate) = match pins.instance {
            1 => (USART1, RCC + 0x18, 14),
            2 => (USART2, RCC + 0x1c, 17),
            _ => panic!(),
        };
        update(enable, 0, 1 << gate);
        write(
            uart + 0x0c,
            (STOCK_SYSTEM_CLOCK_HZ + pins.baud / 2) / pins.baud,
        );
        write(uart, 1 << 3 | 1 << 2 | 1); // TE, RE and UE, 8N1
        Self(uart)
    }

    pub fn receive(&self) -> Option<u8> {
        (read(self.0 + ISR) & (1 << 5) != 0).then(|| read(self.0 + RDR) as u8)
    }

    /// Callers choose whether to wait or interleave work between bytes.
    pub fn try_send(&self, byte: u8) -> bool {
        if read(self.0 + ISR) & (1 << 7) == 0 {
            return false;
        }
        write(self.0 + TDR, byte.into());
        true
    }
}
