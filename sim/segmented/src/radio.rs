//! Polled 8N1 transport on the radio pins from the selected board profile.
use crate::registers::{RCC, alternate_function, read, update, write};
use miot_session::Frame;
use purifier_f0_boards::{STOCK_SYSTEM_CLOCK_HZ, UartPins};

const USART1: u32 = 0x4001_3800;
const USART2: u32 = 0x4000_4400;
const ISR: u32 = 0x1c;
const RDR: u32 = 0x24;
const TDR: u32 = 0x28;

pub struct Radio(u32);

impl Radio {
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
}

/// The radio replies only after a complete line. Interleave each transmitted
/// byte with contact checks and sensor sampling, even if TXE stays low.
#[derive(Default)]
pub struct Reply {
    pending: Option<Frame>,
    offset: usize,
}

impl Reply {
    pub fn enqueue(&mut self, frame: Option<Frame>) {
        self.pending = frame;
        self.offset = 0;
    }

    pub fn sending(&mut self, radio: &Radio) -> bool {
        let Some(frame) = &self.pending else {
            return false;
        };
        if read(radio.0 + ISR) & (1 << 7) != 0 {
            let bytes = frame.as_bytes();
            write(radio.0 + TDR, bytes[self.offset].into());
            self.offset += 1;
            if self.offset == bytes.len() {
                self.pending = None;
            }
        }
        true
    }
}
