//! Compile-time clock and peripheral configuration for board declarations.
//! clock.rs resolves the bus clocks. spi.rs combines the selected clock,
//! pad limits and device timing to determine the display divider.
//! All rates are in Hz. Only fixed-point integer arithmetic is needed.
#![no_std]
#![forbid(unsafe_code)]

mod clock;
mod i2c;
mod spi;
pub mod transport;
mod uart;

pub use clock::{ClockTree, Clocks, Oscillator, Pll, Watchdog, pwm_period};
pub use i2c::{
    AmbiguousI2cRole, I2cBus, I2cDevice, I2cRole, I2cRoute, SerialMemory, standard_timingr,
};
pub use spi::{Spi, SpiDevice, SpiMode, SpiPads, SpiPort, SpiSlew};
pub use uart::{Uart, UartDevice, UartPort};

/// Physical connections, including each device sharing a bus.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Buses {
    /// Dedicated DMA serial output, if fitted.
    pub spi: Option<SpiPort>,
    /// All active two-wire buses.
    pub i2c: &'static [I2cBus],
    /// Full-duplex 8N1 links.
    pub serial: &'static [UartPort],
}

impl Buses {
    /// Select timing by the physical I²C instance claimed by the HAL.
    pub const fn i2c_port(self, instance: u8) -> I2cBus {
        let mut i = 0;
        while i < self.i2c.len() {
            if self.i2c[i].instance == instance {
                return self.i2c[i];
            }
            i += 1;
        }
        panic!("I2C controller missing from board wiring")
    }

    /// Select timing by the physical UART instance claimed by the HAL.
    pub const fn uart_port(self, instance: u8) -> UartPort {
        let mut i = 0;
        while i < self.serial.len() {
            if self.serial[i].instance == instance {
                return self.serial[i];
            }
            i += 1;
        }
        panic!("UART controller missing from board wiring")
    }
}
