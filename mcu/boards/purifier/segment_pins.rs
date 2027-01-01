//! Electrical connections shared by the Cortex-M0 segment controller bindings.
pub use stm32f0_wiring::{Pin, STOCK_APPLICATION_BASE, UartPins};

/// Timer routing observed in the controller application.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TimerOutput {
    /// Output pad.
    pub pin: Pin,
    /// Peripheral number.
    pub timer: u8,
    /// Output compare channel.
    pub channel: u8,
}

impl TimerOutput {
    /// PWM output with an active-high pulse and an inactive GPIO low.
    pub const fn active_high_idle_low(pin: Pin, timer: u8, channel: u8) -> Self {
        Self {
            pin,
            timer,
            channel,
        }
    }
}

/// Function identified for a physical button by the reference application.
/// The product's KeyLayout owns all gesture and wake behavior.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum KeyLabel {
    /// Dedicated power button.
    Power,
    /// Dedicated mode button.
    Mode,
    /// Combined power and mode button.
    PowerMode,
    /// Display brightness button.
    Brightness,
}

/// Output-only GPIO link. The MCU drives each bit while the clock is low.
/// The simulator reads it on the rising edge. Electrical margins are unknown.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PanelBus {
    /// Serial clock.
    pub clock: Pin,
    /// Serial data.
    pub data: Pin,
    /// Active-low strobe on the three-wire controller.
    pub strobe: Option<Pin>,
}

impl PanelBus {
    /// MSB first, with start and stop on the data line and a driven ninth bit.
    pub const fn gpio_msb_first(clock: Pin, data: Pin) -> Self {
        Self {
            clock,
            data,
            strobe: None,
        }
    }

    /// LSB first with an active-low strobe and the last bit held between frames.
    pub const fn gpio_lsb_first(clock: Pin, data: Pin, active_low_strobe: Pin) -> Self {
        Self {
            clock,
            data,
            strobe: Some(active_low_strobe),
        }
    }
}

/// Sensor UART and optional control line driven high at startup.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ParticleConnection {
    /// Command and measurement link, viewed from the MCU.
    pub uart: UartPins,
    /// Output driven high before UART initialization, if routed.
    pub control: Option<Pin>,
}

/// Filter contact with an internal pull-up.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DoorContact {
    /// Input pad.
    pub pin: Pin,
    /// Level reported while the filter compartment is open.
    pub open: super::OpenLevel,
}

impl DoorContact {
    /// Filter compartment contact with an internal pull-up.
    pub const fn pulled_up(pin: Pin, open: super::OpenLevel) -> Self {
        Self { pin, open }
    }
}

/// Active-high timer waveform, initially low. Feedback is an unpulled GPIO
/// whose rising edges are counted by the cooperative loop.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MotorConnection {
    /// Timer route selected for the drive waveform.
    pub drive: TimerOutput,
    /// Rising-edge tachometer pad.
    pub feedback: Pin,
}

impl MotorConnection {
    /// Polled rising-edge feedback on an unpulled input.
    pub const fn rising_feedback_no_pull(drive: TimerOutput, feedback: Pin) -> Self {
        Self { drive, feedback }
    }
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
    /// Timing and rounding required by the single-shot climate client.
    pub measurement: Option<crate::sensors::Sht4xAcquisition>,
}

impl StandardI2c {
    /// Standard-mode open-drain bus with internal pull-ups and derived mux.
    pub const fn pulled_up(
        instance: u8,
        scl: Pin,
        sda: Pin,
        devices: &'static [bus_config::I2cDevice],
        measurement: Option<crate::sensors::Sht4xAcquisition>,
    ) -> Self {
        Self {
            instance,
            scl,
            sda,
            pin_mux: stm32f0_wiring::I2cPinMux::resolve(instance, scl, sda),
            pads: I2cPads::OpenDrainWithInternalPullUps,
            devices,
            measurement,
        }
    }

    /// Name the cooperative client that owns this controller.
    ///
    /// # Errors
    /// Shared controllers require transaction arbitration. An unknown
    /// target cannot use the EEPROM or climate adapter.
    pub const fn client(self) -> Result<&'static str, &'static str> {
        let [device] = self.devices else {
            return Err(
                "each polled I2C controller needs one client; shared controllers require transaction arbitration",
            );
        };
        if device.role.matches(crate::devices::EEPROM.role) {
            if self.measurement.is_some() {
                return Err("only an SHT4x attachment selects a single-shot conversion");
            }
            Ok("EEPROM")
        } else if device.role.matches(crate::devices::SHT4X.role) {
            if self.measurement.is_none() {
                return Err("SHT4x attachment requires a measurement policy");
            }
            Ok("ambient sensor")
        } else {
            Err("polled I2C has no client for the attached target role")
        }
    }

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
    /// Output observed low on the two 3C revisions. Electrical role unconfirmed.
    pub held_low: Option<Pin>,
    /// Link to the radio module.
    pub radio_uart: UartPins,
    /// Particle measurement frames.
    pub particles: ParticleConnection,
    /// Physical Standard-mode buses and their attachments.
    pub i2c: &'static [StandardI2c],
    /// Segmented display link.
    pub panel: Option<PanelBus>,
    /// Active-low primary and secondary keys with internal pull-ups.
    pub keys: [Pin; 2],
    /// The catalogue shows key names. The scanner only needs the GPIO inputs.
    #[cfg(full_catalogue)]
    pub key_labels: [KeyLabel; 2],
    /// Filter compartment contact. Its open level is declared by the board.
    pub door: DoorContact,
    /// Motor command and feedback connections.
    pub motor: MotorConnection,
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
            if let Err(reason) = self.i2c[bus].client() {
                return Err(reason);
            }
            bus += 1;
        }
        if self.bus_for(crate::devices::EEPROM.role).is_none() {
            return Err("polled EEPROM needs an I2C bus");
        }
        Ok(())
    }
}
