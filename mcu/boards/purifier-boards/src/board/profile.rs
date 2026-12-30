//! Wiring data for the STM32F0 segment display controllers.

use purifier_profiles::segmented::ProtocolProfile;

pub use stm32f0_wiring::{I2cBus, Pin, STOCK_APPLICATION_BASE, STOCK_SYSTEM_CLOCK_HZ, UartPins};

pub(super) const USART2_PA2_PA3: UartPins = UartPins {
    instance: 2,
    tx: Pin::Pa(2),
    rx: Pin::Pa(3),
    alternate_function: 1,
    baud: 9600,
};

/// Local controls, in the order of the two active-low inputs.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum KeyLayout {
    /// A combined power and mode key, then a brightness key.
    Combined,
    /// Separate power and mode keys with a long press to toggle lock.
    ModeWithLock,
    /// Separate power and mode keys. Mode wakes a dark display on tap
    /// and clears the child lock during a seven-second hold.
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
    /// The drive envelope can extend beyond the highest Auto speed.
    pub motor_limits: &'static purifier_core::motor::RpmLimits,
    /// Rising tachometer edges counted per revolution.
    pub pulses_per_rev: u32,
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
    /// Sparse records stored on this bus, independent of the radio map.
    pub storage: purifier_profiles::storage::SparseLayout,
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

/// Role of the primary OLED key interrupt. A dedicated controller is
/// acknowledged by its reader. Scanned panels latch a pulse until sampled.
#[derive(Clone, Copy, Eq, PartialEq, Debug)]
pub enum KeyLine {
    /// Controller with its own bus. Rear button sampling is independent.
    DedicatedInterrupt,
    /// Active-low interrupt serviced on the shared climate bus.
    SharedInterrupt,
    /// Active-low GPIO button.
    ActiveLow,
    /// Active-high GPIO button.
    ActiveHigh,
}

impl KeyLine {
    /// Whether an interrupt must be masked until a task rearms it.
    #[must_use]
    pub const fn rearm_after_read(self) -> bool {
        matches!(self, Self::DedicatedInterrupt)
    }

    /// Level or interrupt assertion between edges.
    #[must_use]
    pub const fn asserted(self, high: bool) -> bool {
        high == matches!(self, Self::ActiveHigh | Self::DedicatedInterrupt)
    }
}
