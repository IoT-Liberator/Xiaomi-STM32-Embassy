/// The selected fan level. The wire value zero selects automatic mode.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum FanLevel {
    /// Use the target humidity.
    Auto = 0,
    /// First manual level.
    One = 1,
    /// Second manual level.
    Two = 2,
    /// Third manual level.
    Three = 3,
}

impl FanLevel {
    pub(crate) fn from_wire(value: i32) -> Option<Self> {
        match value {
            0 => Some(Self::Auto),
            1 => Some(Self::One),
            2 => Some(Self::Two),
            3 => Some(Self::Three),
            _ => None,
        }
    }
}

/// Requested humidification mode for the model. This is host intent.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Demand {
    /// Humidification turned off by the host.
    Off,
    /// Automatic humidification using the stored target.
    Automatic {
        /// Relative humidity target in percent.
        target_percent: u8,
    },
    /// Manual humidification at the selected level.
    Manual(FanLevel),
}

/// A snapshot of measurements supplied by a simulator or future sensor adapter.
///
/// A missing measurement is represented by `None`. Values outside the CA4
/// protocol domain are unavailable on the radio link.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Observations {
    /// Fault status from the source, without inferred fault conditions.
    pub fault_code: Option<u8>,
    /// Raw MIoT water-level units, including the values above 100 in its spec.
    pub water_level: Option<u8>,
    /// Celsius in tenths of a degree.
    pub temperature_tenths_celsius: Option<i16>,
    /// Relative humidity in whole percent.
    pub relative_humidity_percent: Option<u8>,
    /// Reported fan speed in revolutions per minute.
    pub actual_speed_rpm: Option<u16>,
    /// Raw values at 2:9 through 2:11 when provided by a reference fixture.
    /// Their physical meaning is unresolved. They never select a motor speed.
    pub auxiliary: Option<[u16; 3]>,
}

/// Volatile CA4 settings and observations for the host model.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Humidifier {
    pub(crate) on: bool,
    pub(crate) fan_level: FanLevel,
    pub(crate) target_humidity: u8,
    pub(crate) dry_enabled: bool,
    pub(crate) alarm_enabled: bool,
    pub(crate) brightness: u8,
    pub(crate) controls_locked: bool,
    pub(crate) clean_requested: bool,
    pub(crate) observations: Observations,
}

impl Default for Humidifier {
    fn default() -> Self {
        Self {
            on: false,
            fan_level: FanLevel::Auto,
            target_humidity: 50,
            dry_enabled: false,
            alarm_enabled: false,
            brightness: 0,
            controls_locked: false,
            clean_requested: false,
            observations: Observations::default(),
        }
    }
}

impl Humidifier {
    /// The humidification mode requested by the current settings.
    ///
    /// The settings are independent of observed water, measured humidity and
    /// motor feedback. Physical permission to run would require a qualified
    /// control path with its own interlocks.
    pub fn demand(&self) -> Demand {
        if !self.on {
            return Demand::Off;
        }
        match self.fan_level {
            FanLevel::Auto => Demand::Automatic {
                target_percent: self.target_humidity,
            },
            level => Demand::Manual(level),
        }
    }

    /// Replace the entire observation snapshot, including explicitly missing readings.
    pub fn observe(&mut self, snapshot: Observations) {
        self.observations = snapshot;
    }
}
