//! Electrical connections shared by the Cortex-M0 segment controller bindings.
pub use stm32f0_wiring::{Pin, STOCK_APPLICATION_BASE, UartPins};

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

/// A dedicated hardware I²C connection. Each independent polled client
/// has one Standard-mode controller and one addressed device.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct StandardI2c {
    /// Controller number.
    pub instance: u8,
    /// Route to each pad. Some observed pins have fixed routing.
    pub pin_mux: stm32f0_wiring::I2cPinMux,
    /// Serial clock.
    pub scl: Pin,
    /// Serial data.
    pub sda: Pin,
    /// Installed component and selected seven-bit address.
    pub device: bus_config::I2cDevice,
}

impl StandardI2c {
    /// Resolve the pins and timing used by both nonblocking I²C clients.
    pub const fn setup(&self, clocks: bus_config::Clocks) -> stm32f0_wiring::I2cSetup {
        stm32f0_wiring::I2cSetup::resolve(clocks, self.instance, self.scl, self.sda, self.pin_mux)
    }

    /// Same attachment for inspection and for construction of the virtual bus.
    pub const fn bus(&'static self) -> bus_config::I2cBus {
        bus_config::I2cBus::standard(self.instance, core::slice::from_ref(&self.device))
    }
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
    pub eeprom: StandardI2c,
    /// Separate bus for ambient temperature and relative humidity.
    pub climate: Option<StandardI2c>,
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
