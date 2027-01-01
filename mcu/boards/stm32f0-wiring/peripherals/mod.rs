//! STM32F030C8 clocks and GPIO mux shared by polled peripherals (RM0360).
use stm32f0_wiring::{Clocks, Pin, flash_access_register, pll_register};
pub mod uart;

pub const RCC: u32 = 0x4002_1000;
const FLASH_ACR: u32 = 0x4002_2000;
const GPIO_A: u32 = 0x4800_0000;

pub fn read(address: u32) -> u32 {
    // SAFETY: this module uses aligned, word-readable peripheral registers.
    unsafe { (address as *const u32).read_volatile() }
}

pub fn write(address: u32, value: u32) {
    // SAFETY: the peripheral owner is the only writer to these aligned peripheral registers.
    unsafe { (address as *mut u32).write_volatile(value) }
}

pub fn update(address: u32, mask: u32, bits: u32) {
    write(address, read(address) & !mask | bits);
}

pub fn clocks(clocks: Clocks) {
    // A loader may leave the PLL running. Select HSI before changing PLLMUL.
    update(RCC, 0, 1);
    while read(RCC) & 2 == 0 {}
    update(RCC + 4, 3, 0);
    while read(RCC + 4) & 0x0c != 0 {}
    update(RCC, 1 << 24, 0);
    while read(RCC) & (1 << 25) != 0 {}
    // RM0360. Enable prefetch and select latency before switching SYSCLK.
    write(FLASH_ACR, flash_access_register(clocks));
    write(RCC + 4, pll_register(clocks));
    update(RCC, 0, 1 << 24);
    while read(RCC) & (1 << 25) == 0 {}
    update(RCC + 4, 3, 2);
    while read(RCC + 4) & 0x0c != 8 {}
}

pub fn alternate_function(pin: Pin, af: u8) {
    let (port, index) = gpio(pin);
    let afr = port + 0x20 + u32::from(index / 8) * 4;
    let shift = index % 8 * 4;
    update(afr, 15 << shift, u32::from(af) << shift);
    update(port, 3 << (index * 2), 2 << (index * 2));
}

pub fn gpio(pin: Pin) -> (u32, u8) {
    let (port, n) = match pin {
        Pin::Pa(n) => (0, n),
        Pin::Pb(n) => (1, n),
        Pin::Pc(n) => (2, n),
        Pin::Pf(n) => (5, n),
    };
    update(RCC + 0x14, 0, 1 << (17 + port));
    (GPIO_A + 1024 * port, n)
}
