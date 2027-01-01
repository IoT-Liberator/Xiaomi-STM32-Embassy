// Adapted from IoT-Liberator/CortexSim 72932f29. See CortexSim-LICENSE and CortexSim-NOTICE.
//! Initial host, sensor and load conditions for a test run.
use super::AfterReset;
use crate::devices::fan::FanParams;

/// Stimuli and fixture state, independent of the product catalogue.
pub struct ProductOptions {
    /// Particle frame family supplied by this fixture.
    pub header: u8,
    /// State of a connected control pin before the first firmware edge.
    pub initially_asleep: bool,
    /// Instant serial logging for instrumented images only.
    pub instant_log_uart: bool,
    /// Supply the synthetic boot alias used by the transfer fixtures.
    pub boot_alias: bool,
    /// The host answers in chunks of this many ms (0: no host).
    pub host_step_ms: u64,
    /// Particle sensor frame period (0: only what a test sends).
    pub pms_period_ms: u64,
    /// The control line puts the particle sensor to sleep while low, also
    /// from power-on until it is raised for the first time. Off
    /// by default: the simulator firmware never raises the line.
    pub pms_control: bool,
    /// EEPROM contents at power-on (None: erased, with the family marker
    /// where the product has one).
    pub eeprom: Option<Vec<u8>>,
    pub fan: FanParams,
    pub after_reset: AfterReset,
    /// Whether the board has a tag reader, and a tag in its field.
    pub reader: bool,
    pub filter_tag: bool,
}

impl ProductOptions {
    /// Fixture with a live H42 stream and no simulated boot ROM.
    pub fn streaming() -> Self {
        Self {
            pms_control: true,
            header: 0x42,
            initially_asleep: false,
            instant_log_uart: true,
            boot_alias: false,
            fan: FanParams::divided_feedback(),
            ..Self::default()
        }
    }
}

impl Default for ProductOptions {
    fn default() -> Self {
        ProductOptions {
            host_step_ms: 20,
            header: 0x44,
            initially_asleep: true,
            instant_log_uart: false,
            boot_alias: true,
            pms_period_ms: 1000,
            pms_control: false,
            eeprom: None,
            // The common test bench assumes 15 pulses per turn and a
            // direct feedback ratio. Use an explicit fixture for other motors.
            fan: FanParams::direct_feedback(),
            after_reset: AfterReset::Halt,
            reader: true,
            filter_tag: false,
        }
    }
}
