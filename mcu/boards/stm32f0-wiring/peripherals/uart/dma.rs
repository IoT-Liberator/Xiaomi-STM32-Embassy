//! STM32F030C8 radio receiver. At 115200 baud a second byte can arrive
//! during a curve calculation. DMA preserves the stream without masking
//! motor deadlines or waiting for the end of a command.
use super::{ISR, RCC, RDR, USART1, Uart, read, update, write};

const DMA: u32 = 0x4002_0000;
const IFCR: u32 = DMA + 4;
const HALF: u32 = 4;
const FULL: u32 = 2;
const ERROR: u32 = 8;
const SIZE: u32 = stm32f0_wiring::RADIO_DMA_BYTES;

/// One radio port. Only DMA reads the USART receive register.
pub struct Buffered {
    uart: Uart,
    buffer: *mut u8,
    next: u32,
}

impl Buffered {
    /// Enable the default DMA1 request mapping from RM0360. USART1 RX
    /// uses channel 3, USART2 RX channel 5. The sensor port stays polled.
    ///
    /// # Safety
    /// Reserve 32 bytes of SRAM at `buffer` for this receiver until reset.
    /// No other peripheral can request the selected channel.
    pub unsafe fn new(uart: Uart, buffer: *mut u8) -> Self {
        let mut port = Self {
            uart,
            buffer,
            next: 0,
        };
        update(RCC + 0x14, 0, 1); // DMA1EN
        if port.uart.0 == USART1 {
            update(0x4001_0000, 1 << 10, 0); // USART1_RX_DMA_RMP
        }
        port.restart();
        port
    }

    fn channel(&self) -> u32 {
        if self.uart.0 == USART1 { 3 } else { 5 }
    }

    fn control(&self) -> u32 {
        DMA + 8 + (self.channel() - 1) * 20
    }

    fn shift(&self) -> u32 {
        (self.channel() - 1) * 4
    }

    fn restart(&mut self) {
        let control = self.control();
        write(control, 0);
        write(IFCR, 1 << self.shift());
        write(control + 4, SIZE);
        write(control + 8, self.uart.0 + RDR);
        write(control + 12, self.buffer as u32);
        self.next = 0;
        write(control, (1 << 7) | (1 << 5) | 1); // MINC, CIRC, EN
        update(self.uart.0 + 8, 0, 1 << 6); // CR3.DMAR
    }

    /// Keep a half-buffer flag until the last byte in that half has been
    /// consumed. Both set means the producer has reached the next boundary
    /// before the reader caught up. A wrapped CNDTR can then look empty.
    pub fn receive(&mut self) -> Result<Option<u8>, ()> {
        let end = SIZE.wrapping_sub(read(self.control() + 4)) % SIZE;
        let byte = (self.next != end).then(|| {
            // SAFETY: next is always modulo SIZE. Read before checking for
            // overwrite so a concurrent wrap invalidates this byte too.
            unsafe { self.buffer.add(self.next as usize).read_volatile() }
        });
        let flags = read(DMA) >> self.shift();
        let errors = read(self.uart.0 + ISR) & 15;
        if errors != 0 || flags & ERROR != 0 || flags & (HALF | FULL) == HALF | FULL {
            write(self.uart.0 + 0x20, errors);
            self.restart();
            return Err(());
        }
        if byte.is_some() {
            self.next = (self.next + 1) % SIZE;
            if self.next == SIZE / 2 {
                write(IFCR, HALF << self.shift());
            } else if self.next == 0 {
                write(IFCR, FULL << self.shift());
            }
        }
        Ok(byte)
    }

    pub fn try_send(&self, byte: u8) -> bool {
        self.uart.try_send(byte)
    }
}
