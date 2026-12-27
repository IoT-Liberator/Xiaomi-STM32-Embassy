//! Passive wiring types for the STM32F0 (Arm Cortex-M0) simulation profiles.
//! Purifier, fan and humidifier boards select their own routes and peripherals.
//! The base and clock describe the observed images, not an installer layout.
#![no_std]
#![forbid(unsafe_code)]

/// Vector base in the observed stock images. The loader region is absent.
pub const STOCK_APPLICATION_BASE: u32 = 0x0800_2000;

/// Nominal SYSCLK after selecting HSI/2 and PLL ×12.
pub const STOCK_SYSTEM_CLOCK_HZ: u32 = 48_000_000;

/// An STM32 GPIO port and index.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Pin {
    /// Port A.
    Pa(u8),
    /// Port B.
    Pb(u8),
    /// Port C.
    Pc(u8),
    /// Port F.
    Pf(u8),
}

/// Observed UART pinmux and bit rate. The profiled UARTs use 8N1 framing.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct UartPins {
    /// USART peripheral number.
    pub instance: u8,
    /// MCU transmit pin.
    pub tx: Pin,
    /// MCU receive pin.
    pub rx: Pin,
    /// Alternate function common to both pins.
    pub alternate_function: u8,
    /// Configured bits per second.
    pub baud: u32,
}

/// I²C bus observation. An address or probe does not establish a fitted part.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct I2cBus {
    /// Clock pin.
    pub scl: Pin,
    /// Data pin.
    pub sda: Pin,
    /// Peripheral number and alternate function for hardware I²C.
    pub peripheral: Option<(u8, u8)>,
    /// Seven-bit addresses observed in transactions or probes.
    pub addresses: &'static [u8],
}
