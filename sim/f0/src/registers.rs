//! STM32F030C8 clocks and GPIO mux shared by the simulated peripherals (RM0360).
use smartmi_f0_board::Pin;

/// Simulator mailbox after the SRAM vectors and retained reset notes.
pub const MAILBOX: u32 = 0x2000_0100;
pub const RCC: u32 = 0x4002_1000;
const FLASH_ACR: u32 = 0x4002_2000;
const GPIO_A: u32 = 0x4800_0000;
pub const GPIO_B: u32 = 0x4800_0400;
pub fn read(address: u32) -> u32 {
    // SAFETY: this module uses aligned, word-readable simulated registers.
    unsafe { (address as *const u32).read_volatile() }
}

pub fn write(address: u32, value: u32) {
    // SAFETY: the probe is the only writer to these aligned simulated registers.
    unsafe { (address as *mut u32).write_volatile(value) }
}

pub fn update(address: u32, mask: u32, bits: u32) {
    write(address, read(address) & !mask | bits);
}

pub fn clocks() {
    // HSI / 2 × 12. Set one flash wait state before switching SYSCLK.
    write(FLASH_ACR, 0x11);
    write(RCC + 4, 10 << 18);
    update(RCC, 0, 1 << 24);
    while read(RCC) & (1 << 25) == 0 {}
    update(RCC + 4, 3, 2);
    while read(RCC + 4) & 0x0c != 8 {}
}

pub fn alternate_function(pin: Pin, af: u8) {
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
