use crate::products::{ProductSpec, ReferenceProfile};
use smartmi_link::Reference;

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
    /// The last two words supply 2:10 and 2:11. The first stays reserved for
    /// compatibility with three-word fixtures. It cannot replace the 2:9 clock.
    pub auxiliary: Option<[u16; 3]>,
}

/// Volatile CA4 settings and observations for the host model.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Humidifier {
    pub(crate) product: &'static ProductSpec,
    pub(crate) observed: Option<&'static ReferenceProfile>,
    // None selects the startup values. A supplied pair can independently
    // mark either channel unavailable without reintroducing a startup value.
    pub(crate) auxiliary_override: Option<[Option<u16>; 2]>,
    pub(crate) on: bool,
    pub(crate) power_time: crate::power_time::PowerTime,
    pub(crate) fan_level: FanLevel,
    pub(crate) target_humidity: u8,
    pub(crate) dry_enabled: bool,
    pub(crate) alarm_enabled: bool,
    pub(crate) brightness: u8,
    pub(crate) controls_locked: bool,
    pub(crate) clean_requested: bool,
    pub(crate) observations: Observations,
    pub(crate) temperature_tenths_fahrenheit: Option<i16>,
}

impl Humidifier {
    /// Model-only exchange. No measured firmware defaults are assumed.
    pub fn new(product: &'static ProductSpec) -> Self {
        Self {
            product,
            observed: None,
            auxiliary_override: None,
            on: false,
            power_time: Default::default(),
            fan_level: FanLevel::Auto,
            target_humidity: 50_u8.clamp(product.limits.min_humidity, product.limits.max_humidity),
            dry_enabled: false,
            alarm_enabled: false,
            brightness: 0,
            controls_locked: false,
            clean_requested: false,
            observations: Observations::default(),
            temperature_tenths_fahrenheit: None,
        }
    }

    /// A versioned exchange must name an observed revision of this product.
    /// Power, manual operation and lock remain off after preference initialization.
    pub fn for_revision(product: &'static ProductSpec, reference: Reference) -> Option<Self> {
        if *reference.protocol() != product.protocol {
            return None;
        }
        let defaults = &product.observed;
        Some(Self {
            observed: Some(defaults),
            target_humidity: defaults.target_humidity,
            dry_enabled: defaults.dry,
            alarm_enabled: defaults.alarm,
            brightness: defaults.brightness,
            ..Self::new(product)
        })
    }

    /// Override the current snapshot's raw fields independently. A subsequent
    /// observation replaces both, even if the new climate sample fails its CRC.
    pub fn override_auxiliary(&mut self, byte: Option<u8>, word: Option<u16>) {
        self.auxiliary_override = Some([byte.map(u16::from), word]);
    }

    pub(crate) fn auxiliary_fields(&self) -> [Option<u16>; 2] {
        if let Some(fields) = self.auxiliary_override {
            return fields;
        }
        if let Some([_, first, second]) = self.observations.auxiliary {
            // The versioned contract limits 2:10 to a byte. A model-only
            // observation can carry a full-width word.
            let first = match self.observed {
                Some(_) => u8::try_from(first).ok().map(u16::from),
                _ => Some(first),
            };
            return [first, Some(second)];
        }
        match self.observed {
            // In the simulated application 2:10 starts zeroed and 2:11 is
            // initialized separately. Neither field is the 7:1 speed reading.
            Some(values) => [
                Some(values.auxiliary_byte.into()),
                Some(values.auxiliary_word),
            ],
            _ => [None, None],
        }
    }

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

    /// Replace the snapshot using the temperature word from a validated
    /// SHT3x frame. The raw word supersedes the snapshot's Celsius field.
    pub fn observe_sht3x(&mut self, mut snapshot: Observations, raw: u16) {
        const SCALE: i32 = u16::MAX as i32;
        // The full 16-bit scale maps to -45..130 °C or -49..266 °F.
        // Check the CA4 range before rounding either display value.
        let celsius = i32::from(raw) * 1750 - 450 * SCALE;
        if !(-400 * SCALE..=1250 * SCALE).contains(&celsius) {
            snapshot.temperature_tenths_celsius = None;
            self.observe(snapshot);
            return;
        }

        let fahrenheit = i32::from(raw) * 3150 - 490 * SCALE;
        let nearest = |n: i32| ((n + n.signum() * (SCALE / 2)) / SCALE) as i16;
        snapshot.temperature_tenths_celsius = Some(nearest(celsius));
        self.auxiliary_override = None;
        self.temperature_tenths_fahrenheit = Some(nearest(fahrenheit));
        self.observations = snapshot;
    }

    /// Replace the entire observation snapshot, including explicitly missing readings.
    pub fn observe(&mut self, mut snapshot: Observations) {
        self.auxiliary_override = None;
        // Hosts that supply tenths of a degree have already rounded Celsius.
        snapshot.temperature_tenths_celsius = snapshot
            .temperature_tenths_celsius
            .filter(|value| (-400..=1250).contains(value));
        self.temperature_tenths_fahrenheit = snapshot.temperature_tenths_celsius.map(|value| {
            let scaled = value * 9;
            (scaled + 2 * scaled.signum()) / 5 + 320
        });
        self.observations = snapshot;
    }
}
