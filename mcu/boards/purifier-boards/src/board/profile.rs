//! Passive wiring observations for the STM32F0 simulation targets.

use purifier_profiles::segmented::ProtocolProfile;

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

pub(super) const USART2_PA2_PA3: UartPins = UartPins {
    instance: 2,
    tx: Pin::Pa(2),
    rx: Pin::Pa(3),
    alternate_function: 1,
    baud: 9600,
};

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

/// Local controls, in the order of the two active-low inputs.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum KeyLayout {
    /// A combined power and mode key, then a brightness key.
    Combined,
    /// Separate power and mode keys with a long press to toggle lock.
    ModeWithLock,
    /// Separate power and mode keys. A mode tap wakes a dark display.
    ModeWithWake,
}

/// Timer routing observed in the controller application.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TimerOutput {
    /// Output pad.
    pub pin: Pin,
    /// GPIO alternate function.
    pub alternate_function: u8,
    /// Peripheral number.
    pub timer: u8,
    /// Output compare channel.
    pub channel: u8,
}

/// The 3C writes MSB first. The 4 Lite adds a strobe and shifts LSB first.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PanelBus {
    /// Serial clock.
    pub clock: Pin,
    /// Serial data.
    pub data: Pin,
    /// Active-low strobe on the three-wire controller.
    pub strobe: Option<Pin>,
}

/// Observed I²C2 route with fixed-function pins. The simulated sensor answers
/// SHT4x commands at address 0x44.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ClimateBus {
    /// Serial clock.
    pub scl: Pin,
    /// Serial data.
    pub sda: Pin,
    /// Seven-bit peripheral address.
    pub address: u8,
}

/// Pin assignments from register setup and interaction with the simulated board.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BoardProfile {
    /// Behaviour of short and long presses.
    pub key_layout: KeyLayout,
    /// Motor calibration, independent of the radio schedule and display wiring.
    pub speeds: &'static purifier_core::profile::SpeedProfile,
    /// Identity exchange and radio report schedule.
    pub protocol: &'static ProtocolProfile,
    /// Output observed high with a running particle sensor.
    pub particle_enable: Option<Pin>,
    /// Output observed low on the two 3C revisions. Electrical role unconfirmed.
    pub held_low: Option<Pin>,
    /// Link to the radio module.
    pub radio_uart: UartPins,
    /// Particle measurement frames.
    pub pms_uart: UartPins,
    /// EEPROM with 16-bit addressing.
    pub eeprom: I2cBus,
    /// Separate bus for ambient temperature and relative humidity.
    pub climate: Option<ClimateBus>,
    /// Segmented display link.
    pub panel: PanelBus,
    /// Active-low primary and secondary keys, in application order.
    pub keys: [Pin; 2],
    /// Filter compartment contact, high when open.
    pub door: Pin,
    /// Fan feedback, counted on rising edges.
    pub fg: Pin,
    /// Observed fan command timer.
    pub fan_clock: TimerOutput,
    /// Observed buzzer timer.
    pub buzzer: TimerOutput,
    /// Holding this input high avoided the factory test at startup.
    pub normal_boot_high: Option<Pin>,
}
