//! Electrical connections shared by the Cortex-M0 segment controller bindings.
pub use stm32f0_wiring::{I2cBus, Pin, STOCK_APPLICATION_BASE, UartPins};

#[cfg(any(
    full_catalogue,
    feature = "wiring-mb4",
    feature = "wiring-mb4a",
    feature = "wiring-rmb1"
))]
pub(super) const USART2_PA2_PA3: UartPins = UartPins {
    instance: 2,
    tx: Pin::Pa(2),
    rx: Pin::Pa(3),
    alternate_function: 1,
    baud: crate::devices::PARTICLES.baud,
};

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

/// Hardware I²C route to the ambient sensor.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ClimateBus {
    /// I²C peripheral number.
    pub instance: u8,
    /// GPIO mux for the two bus pins.
    pub pin_mux: stm32f0_wiring::I2cPinMux,
    /// Serial clock.
    pub scl: Pin,
    /// Serial data.
    pub sda: Pin,
    /// Seven-bit peripheral address.
    pub address: u8,
}

/// Mechanical and electrical routing for a segment panel controller.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SegmentPins {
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
    pub panel: Option<PanelBus>,
    /// Active-low primary and secondary keys, in application order.
    pub keys: [Pin; 2],
    /// Filter compartment contact. Its open level is declared by the board.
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

#[cfg(any(
    full_catalogue,
    feature = "wiring-mb4",
    feature = "wiring-mb4a",
    feature = "wiring-rmb1"
))]
impl SegmentPins {
    pub(super) const fn eeprom_instance(&self) -> u8 {
        match self.eeprom.peripheral {
            Some((controller, _)) => controller,
            None => panic!("segment EEPROM requires a hardware I²C route"),
        }
    }
}
