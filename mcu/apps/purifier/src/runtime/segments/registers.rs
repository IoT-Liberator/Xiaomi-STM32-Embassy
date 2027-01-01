//! Segment display I/O, millisecond time base and fan clock output.
use super::BOARD;
use crate::stm32f030::gpio;
pub use crate::stm32f030::{RCC, alternate_function, clocks, read, update, write};
use purifier_boards::Pin;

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

pub const TICKS_PER_SECOND: u32 = 1000;

/// TIM6 is free-running at 1 kHz. A pass always takes less than a full wrap.
pub fn timer() {
    update(RCC + 0x1c, 0, 1 << 4);
    write(0x40001028, BOARD.clocks.prescaler(TICKS_PER_SECOND).into());
    write(0x4000102c, 65535);
    write(0x40001014, 1);
    write(0x40001000, 1);
}
pub fn ticks() -> u16 {
    read(0x40001024) as u16
}

pub fn waveform(route: purifier_boards::TimerOutput, hz: u16) {
    let (base, gate) = match route.timer {
        3 => (0x40000400, 1),
        14 => (0x40002000, 8),
        _ => panic!(),
    };
    update(RCC + 0x1c, 0, 1 << gate);
    let ch = route.channel - 1;
    if hz == 0 {
        write(base + 0x20, 0);
        write(base, 0);
        output(route.pin, false);
        return;
    }
    // The timer counts at 1 MHz. Use the closest whole period.
    const COUNTER_HZ: u32 = 1_000_000;
    let period = (COUNTER_HZ + u32::from(hz) / 2) / u32::from(hz);
    // Buffer the period and duty together. Restarting the timer on every
    // ramp tick would repeatedly put the rotor back into its start delay.
    let running = read(base) & 1 != 0;
    if !running {
        write(base, 1 << 7); // ARPE
        write(base + 0x28, BOARD.clocks.prescaler(COUNTER_HZ).into());
        write(base + 0x18 + 4 * u32::from(ch / 2), 0x68 << (8 * (ch % 2)));
    }
    write(base + 0x2c, period - 1);
    write(base + 0x34 + u32::from(ch) * 4, period / 2);
    if running {
        return;
    }
    write(base + 0x14, 1);
    alternate_function(route.pin, route.alternate_function);
    write(base + 0x20, 1 << (4 * ch));
    write(base, (1 << 7) | 1);
}

/// PF6 and PF7 on this board have fixed I2C2 routing in the model.
pub fn open_drain(pin: Pin) {
    let (port, n) = gpio(pin);
    update(port + 4, 0, 1 << n);
    update(port + 0x0c, 3 << (2 * n), 1 << (2 * n));
    update(port, 3 << (2 * n), 2 << (2 * n));
}
