//! Polled 8N1 transport for either the radio or a particle sensor.
//! The board supplies the UART instance, pins and baud rate for each link.
use super::{RCC, alternate_function, read, update, write};
use stm32f0_wiring::{UartPins, UartTiming};

#[allow(dead_code, reason = "The radio-only simulator uses direct polling.")]
pub mod dma;

const USART1: u32 = 0x4001_3800;
const USART2: u32 = 0x4000_4400;
const ISR: u32 = 0x1c;
const RDR: u32 = 0x24;
const TDR: u32 = 0x28;

pub struct Uart(u32);

impl Uart {
    #[inline(always)]
    pub fn start(pins: UartPins, timing: UartTiming) -> Self {
        alternate_function(pins.tx, pins.alternate_function);
        alternate_function(pins.rx, pins.alternate_function);
        let (uart, enable, gate) = match pins.instance {
            1 => {
                // A loader may leave another kernel clock selected.
                update(RCC + 0x30, 3, 0); // USART1SW = APB2
                (USART1, RCC + 0x18, 14)
            }
            2 => (USART2, RCC + 0x1c, 17),
            _ => panic!(),
        };
        update(enable, 0, 1 << gate);
        write(uart + 0x0c, u32::from(timing.brr));
        write(uart, 1 << 3 | 1 << 2 | 1); // TE, RE and UE, 8N1
        Self(uart)
    }

    /// One status snapshot keeps an error associated with its byte.
    /// PE, FE, NF and ORE use the same positions in ISR and ICR.
    pub fn receive_checked(&self) -> Result<Option<u8>, u32> {
        let status = read(self.0 + ISR);
        let byte = (status & (1 << 5) != 0).then(|| read(self.0 + RDR) as u8);
        let errors = status & 15;
        if errors == 0 {
            Ok(byte)
        } else {
            write(self.0 + 0x20, errors);
            Err(errors)
        }
    }

    #[allow(
        dead_code,
        reason = "Buffered radio adapters consume the DMA ring instead."
    )]
    pub fn receive(&self) -> Option<u8> {
        self.receive_checked().ok().flatten()
    }

    /// Callers choose whether to wait or interleave work between bytes.
    pub fn try_send(&self, byte: u8) -> bool {
        if read(self.0 + ISR) & (1 << 7) == 0 {
            return false;
        }
        write(self.0 + TDR, byte.into());
        true
    }

    /// TC asserts once both TDR and the shift register are empty.
    #[allow(dead_code, reason = "The radio-only probe needs just TXE.")]
    pub fn transmit_complete(&self) -> bool {
        read(self.0 + ISR) & (1 << 6) != 0
    }
}
