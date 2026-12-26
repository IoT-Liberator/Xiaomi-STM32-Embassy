//! STM32F030C8 clocks and GPIO mux shared by the simulated peripherals (RM0360).
use purifier_f0_boards::Pin;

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

fn gpio(pin: Pin) -> (u32, u8) {
    let (port, n) = match pin {
        Pin::Pa(n) => (0, n),
        Pin::Pb(n) => (1, n),
        Pin::Pc(n) => (2, n),
        Pin::Pf(n) => (5, n),
    };
    update(RCC + 0x14, 0, 1 << (17 + port));
    (GPIO_A + 1024 * port, n)
}

pub fn input(pin: Pin, pull_up: bool) {
    let (port, n) = gpio(pin);
    update(port, 3 << (2 * n), 0);
    update(port + 0x0c, 3 << (2 * n), u32::from(pull_up) << (2 * n));
}

pub fn high(pin: Pin) -> bool {
    let (port, n) = gpio(pin);
    read(port + 0x10) & (1 << n) != 0
}

pub fn output(pin: Pin, high: bool) {
    let (port, n) = gpio(pin);
    write(port + 0x18, 1 << (if high { n } else { n + 16 }));
    update(port, 3 << (2 * n), 1 << (2 * n));
}

/// TIM6 is free-running at 1 kHz. A pass always takes less than a full wrap.
pub fn timer() {
    update(RCC + 0x1c, 0, 1 << 4);
    write(0x40001028, 47999);
    write(0x4000102c, 65535);
    write(0x40001014, 1);
    write(0x40001000, 1);
}
pub fn ticks() -> u16 {
    read(0x40001024) as u16
}

pub fn waveform(route: purifier_f0_boards::TimerOutput, hz: u16) {
    let (base, gate) = match route.timer {
        3 => (0x40000400, 1),
        14 => (0x40002000, 8),
        _ => panic!(),
    };
    update(RCC + 0x1c, 0, 1 << gate);
    let ch = route.channel - 1;
    write(base + 0x20, 0);
    write(base, 0);
    if hz == 0 {
        output(route.pin, false);
        return;
    }
    // The timer counts at 1 MHz. Use the closest whole period.
    let period = (1_000_000 + u32::from(hz) / 2) / u32::from(hz);
    write(base + 0x28, 47);
    write(base + 0x2c, period - 1);
    write(base + 0x34 + u32::from(ch) * 4, period / 2);
    write(base + 0x18 + 4 * u32::from(ch / 2), 0x60 << (8 * (ch % 2)));
    write(base + 0x14, 1);
    alternate_function(route.pin, route.alternate_function);
    write(base + 0x20, 1 << (4 * ch));
    write(base, 1);
}

/// PF6 and PF7 on this board have fixed I2C2 routing in the model.
pub fn open_drain(pin: Pin) {
    let (port, n) = gpio(pin);
    update(port + 4, 0, 1 << n);
    update(port + 0x0c, 3 << (2 * n), 1 << (2 * n));
    update(port, 3 << (2 * n), 2 << (2 * n));
}
