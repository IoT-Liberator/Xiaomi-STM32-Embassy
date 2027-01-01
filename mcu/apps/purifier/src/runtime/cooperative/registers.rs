//! Segment display I/O, millisecond time base and fan clock output.
use super::BOARD;
use crate::stm32f030::gpio;
pub use crate::stm32f030::{RCC, alternate_function, clocks, read, update, write};
use purifier_boards::Pin;
use purifier_profiles::segment_resources::{TIMEBASE_HZ, WAVEFORM_HZ, Waveform};
use stm32f0_wiring::{I2cPinMux, I2cSetup};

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

pub const TICKS_PER_SECOND: u32 = TIMEBASE_HZ;

/// TIM6 is free-running at 1 kHz. A pass always takes less than a full wrap.
pub fn timer() {
    let route = BOARD.resources.safety;
    let base = route.timebase_base;
    update(RCC + 0x1c, 0, route.timebase_enable);
    write(base + 0x28, route.timebase_prescaler.into());
    write(base + 0x2c, route.timebase_reload.into());
    write(base + 0x14, 1);
    write(base, 1);
}
pub fn ticks() -> u16 {
    read(BOARD.resources.safety.timebase_base + 0x24) as u16
}

pub fn waveform(route: Waveform, hz: u16) {
    let base = route.base;
    update(RCC + 0x1c, 0, route.enable);
    let ch = route.timer.channel - 1;
    if hz == 0 {
        write(base + 0x20, 0);
        write(base, 0);
        output(route.pin, false);
        return;
    }
    // The timer counts at 1 MHz. Use the closest whole period.
    let period = (WAVEFORM_HZ + u32::from(hz) / 2) / u32::from(hz);
    // Buffer the period and duty together. Restarting the timer on every
    // ramp tick would repeatedly put the rotor back into its start delay.
    let running = read(base) & 1 != 0;
    if !running {
        write(base, 1 << 7); // ARPE
        write(base + 0x28, route.prescaler.into());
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

#[inline(always)]
pub fn init_i2c(setup: I2cSetup, pads: purifier_boards::I2cPads) {
    if setup.select_sysclk {
        // RCC_CFGR3.I2C1SW selects SYSCLK instead of the 8 MHz HSI.
        update(RCC + 0x30, 0, 1 << 4);
    }
    i2c_pin(setup.pins[0], setup.pin_mux, pads);
    i2c_pin(setup.pins[1], setup.pin_mux, pads);
    update(RCC + 0x1c, 0, setup.enable);
    write(setup.base + 0x10, setup.timing);
    write(setup.base, 1);
}

#[inline(always)]
fn i2c_pin(pin: Pin, mux: I2cPinMux, pads: purifier_boards::I2cPads) {
    let (port, n) = gpio(pin);
    match pads {
        purifier_boards::I2cPads::OpenDrainWithInternalPullUps => {
            update(port + 4, 0, 1 << n);
            update(port + 0x0c, 3 << (2 * n), 1 << (2 * n));
        }
    }
    match mux {
        I2cPinMux::Alternate(af) => alternate_function(pin, af),
        I2cPinMux::Fixed => update(port, 3 << (2 * n), 2 << (2 * n)),
    }
}
