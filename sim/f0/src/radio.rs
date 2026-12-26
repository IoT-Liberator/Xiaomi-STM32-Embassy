//! The STM32F030C8 register interface used by the simulation peer (RM0360).
use core::convert::Infallible;
use smartmi_f0_board::{Pin, STOCK_SYSTEM_CLOCK_HZ, UartPins};
use smartmi_link::UartTx;

const RCC: u32 = 0x4002_1000;
const FLASH_ACR: u32 = 0x4002_2000;
const GPIO_A: u32 = 0x4800_0000;
const GPIO_B: u32 = 0x4800_0400;
const USART1: u32 = 0x4001_3800;
const USART2: u32 = 0x4000_4400;
const ISR: u32 = 0x1c;
const RDR: u32 = 0x24;
const TDR: u32 = 0x28;

fn read(address: u32) -> u32 {
    // SAFETY: this module uses aligned, word-readable simulated registers.
    unsafe { (address as *const u32).read_volatile() }
}

fn write(address: u32, value: u32) {
    // SAFETY: this module owns the clocks, UART and its two pins on this core.
    unsafe { (address as *mut u32).write_volatile(value) }
}

fn update(address: u32, mask: u32, bits: u32) {
    write(address, read(address) & !mask | bits);
}

fn clocks() {
    // HSI / 2 × 12. Set one flash wait state before switching SYSCLK.
    write(FLASH_ACR, 0x11);
    write(RCC + 4, 10 << 18);
    update(RCC, 0, 1 << 24);
    while read(RCC) & (1 << 25) == 0 {}
    update(RCC + 4, 3, 2);
    while read(RCC + 4) & 0x0c != 8 {}
}

fn alternate_function(pin: Pin, af: u8) {
    let (port, gate, index) = match pin {
        Pin::Pa(index) => (GPIO_A, 17, index),
        Pin::Pb(index) => (GPIO_B, 18, index),
        _ => panic!(),
    };
    update(RCC + 0x14, 0, 1 << gate);
    let afr = port + 0x20 + u32::from(index / 8) * 4;
    let shift = index % 8 * 4;
    update(afr, 15 << shift, u32::from(af) << shift);
    update(port, 3 << (index * 2), 2 << (index * 2));
}

pub struct Radio(u32);

impl Radio {
    pub fn start(pins: UartPins) -> Self {
        clocks();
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

impl UartTx for Radio {
    type Error = Infallible;

    fn write_frame(&mut self, bytes: &[u8]) -> Result<(), Infallible> {
        for &byte in bytes {
            while read(self.0 + ISR) & (1 << 7) == 0 {}
            write(self.0 + TDR, byte.into());
        }
        Ok(())
    }
}
