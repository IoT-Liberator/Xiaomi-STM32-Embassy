//! What one pass of the control loop tells the link: readings, faults and speeds. The applications
//! fill a [`Snapshot`], [`crate::HostLink::poll_tx`] turns it into properties.

use crate::CurveState;

/// Measured and target fan speed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MotorSpeeds {
    /// Measured speed, rpm.
    pub rpm: u16,
    /// Nominal RPM accepted by the drive, before MIIO field conversion.
    pub target_rpm: u16,
}

/// What was read from the filter tag.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FilterTag {
    /// True only when the wear counter is readable and the account matches this UID.
    pub use_readable: bool,
    /// UID, as read.
    pub uid: [u8; 7],
    /// Pages 4–7; `None` when they could not be read.
    pub pages: Option<[u8; 16]>,
}

/// Particle-sensor fields beyond PM2.5 for service 91. Each field is optional.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Particles {
    /// Word 0 for 91:10, CF=1 PM1.0 in µg/m³ on H42 and a compatibility field on H44.
    pub pm1: Option<u16>,
    /// Word 2 for 91:11, CF=1 PM10 in µg/m³ on H42 and a compatibility field on H44.
    pub pm10: Option<u16>,
    /// Speed of the sensor's own fan.
    pub fan: Option<u16>,
    /// Serial number.
    pub serial: Option<[u16; 5]>,
    /// Header byte of its frames, 0x42, 0x43 or 0x44.
    pub kind: Option<u8>,
}

impl Particles {
    /// The two MIIO adapters present the same measurements for GET and `range_get`.
    #[must_use]
    pub const fn words(self, coarse: Option<u16>) -> miio_device::ParticleWords {
        miio_device::ParticleWords {
            pm1: self.pm1,
            pm10: self.pm10,
            sensor_fan: self.fan,
            coarse,
        }
    }

    /// Advertise only the service 91 fields available from the current sensor.
    #[must_use]
    pub fn capabilities(self) -> u16 {
        use miio_device::capabilities;
        let mut bits = 0;
        if self.pm1.is_some() || self.pm10.is_some() {
            bits |= capabilities::PM1_PM10;
        }
        if self.fan.is_some() {
            bits |= capabilities::SENSOR_FAN;
        }
        if self.serial.is_some() {
            bits |= capabilities::SENSOR_SERIAL;
        }
        bits
    }

    /// What stays known of the sensor without a fresh reading.
    #[must_use]
    pub const fn stale(self) -> Self {
        Self {
            pm1: None,
            pm10: None,
            fan: None,
            ..self
        }
    }
}

/// Everything one pass of the control loop tells the link.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Snapshot {
    /// Filter life, or `None` when unknown.
    pub filter: Option<purifier_core::FilterLife>,
    /// PM2.5 in µg/m³; `None` = no valid reading.
    pub pm25: Option<u16>,
    /// Original word from the same frame. Only H42 needs it for legacy radio conversion.
    pub raw_pm25: Option<u16>,
    /// Physically qualified PM10 in µg/m³ for the panel, independent of legacy wire fields.
    pub display_pm10: Option<u16>,
    /// Temperature in 0.1 °C.
    pub temp: Option<i16>,
    /// Relative humidity in 0.1 %.
    pub rh: Option<u16>,
    /// Temperature/humidity sensor fault.
    pub th_fault: bool,
    /// Settings EEPROM unreadable or not recognised.
    pub nvm_fault: bool,
    /// PM sensor has been silent for the stale limit.
    pub pm_fault: bool,
    /// Door is open.
    pub door_open: bool,
    /// Stall retry backoff is active.
    pub stall_backoff: bool,
    /// Motor fault is latched.
    pub latched: bool,
    /// Curve state for 91:30 (see [`crate::curve_state()`]); `None` = not reported.
    pub curve: Option<CurveState>,
    /// Measured and target speed; `None` until the first window.
    pub motor: Option<MotorSpeeds>,
    /// Filter tag; `None` until a tag has been read.
    pub filter_tag: Option<FilterTag>,
    /// Particle-sensor fields for service 91, including the compatibility values.
    pub particles: Particles,
}
