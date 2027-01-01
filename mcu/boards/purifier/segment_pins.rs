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

/// GPIO electrical configuration of a hardware I²C connection.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum I2cPads {
    /// Open-drain outputs with the MCU's internal pull-ups enabled.
    OpenDrainWithInternalPullUps,
}

/// One physical hardware I²C bus configured for Standard mode.
/// Independent polled clients require exclusive controllers until they
/// have an arbiter. The attachment list still describes the wiring.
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
    /// Electrical configuration applied to both pads.
    pub pads: I2cPads,
    /// Attached targets with their selected seven-bit addresses.
    pub devices: &'static [bus_config::I2cDevice],
}

impl StandardI2c {
    /// Resolve the pins and timing used by both nonblocking I²C clients.
    pub const fn setup(&self, clocks: bus_config::Clocks) -> stm32f0_wiring::I2cSetup {
        stm32f0_wiring::I2cSetup::resolve(clocks, self.instance, self.scl, self.sda, self.pin_mux)
    }

    /// Same attachment for inspection and for construction of the virtual bus.
    pub const fn bus(self) -> bus_config::I2cBus {
        bus_config::I2cBus::standard(self.instance, self.devices)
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
    /// Physical Standard-mode buses and their attachments.
    pub i2c: &'static [StandardI2c],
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

impl SegmentPins {
    const fn bus_for(&self, role: bus_config::I2cRole) -> Option<StandardI2c> {
        let mut bus = 0;
        while bus < self.i2c.len() {
            let route = self.i2c[bus];
            let mut device = 0;
            while device < route.devices.len() {
                if route.devices[device].role.matches(role) {
                    return Some(route);
                }
                device += 1;
            }
            bus += 1;
        }
        None
    }

    /// The bus used by the EEPROM client in a validated assembly.
    pub const fn eeprom(&self) -> StandardI2c {
        self.bus_for(crate::devices::EEPROM.role)
            .expect("polled EEPROM needs an I2C bus")
    }

    /// The bus used by the optional ambient sensor in a validated assembly.
    pub const fn climate(&self) -> Option<StandardI2c> {
        self.bus_for(crate::devices::SHT4X.role)
    }

    /// The polled clients program controller state independently.
    pub const fn check_i2c_ownership(&self) -> Result<(), &'static str> {
        let mut bus = 0;
        while bus < self.i2c.len() {
            let devices = self.i2c[bus].devices;
            if devices.len() != 1 {
                return Err(
                    "each polled I2C controller needs one client; shared controllers require transaction arbitration",
                );
            }
            let role = devices[0].role;
            if !role.matches(crate::devices::EEPROM.role)
                && !role.matches(crate::devices::SHT4X.role)
            {
                return Err("polled I2C has no client for the attached target role");
            }
            bus += 1;
        }
        if self.bus_for(crate::devices::EEPROM.role).is_none() {
            return Err("polled EEPROM needs an I2C bus");
        }
        Ok(())
    }
}
