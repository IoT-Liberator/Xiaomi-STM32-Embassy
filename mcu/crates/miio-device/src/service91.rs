//! MIIO service 91. This module owns the extension identifiers and the
//! buffered property lookup. Both UART paths share the firmware identity.
//!
//! For `down get_properties 91 5`, `device/downlink.rs` queues a GET and
//! calls `service91_value` at transmit time. The polled link calls
//! `read_numeric` in `mcu/apps/purifier/src/miio/numeric/mod.rs` directly.
//! `mcu/crates/link-service/src/firmware_version.rs` selects the version.
//! Both use `Service91Identity::write` below for the quoted version and
//! eight lowercase hexadecimal digits of the build identifier.

pub mod access;

use crate::text::Writer;
use crate::wire_value::{WireValue, hex_fixed};

/// Fields of the curve state, 91:30.
pub const CURVE_FIELDS: usize = 16;
/// The `MIoT` service of our extensions (`docs/protocols/service-91/README.md`): 91, away from the services
/// stock devices use.
pub const EXTENSION_SERVICE: u16 = 91;
/// GET 91:5 identifies the installed application on both transports.
pub const FIRMWARE_VERSION_PIID: u16 = 5;

/// Service 91 values (`docs/protocols/service-91/README.md` §3). The write-only ids have none.
pub(crate) fn service91_value(piid: u16, ext: &Service91) -> Result<WireValue, i32> {
    use access::Property;
    match access::read(piid, ext.capabilities)? {
        Property::Version => Some(WireValue::Num(EXTENSION_VERSION)),
        Property::Capabilities => Some(WireValue::Num(ext.capabilities)),
        Property::Faults => Some(WireValue::Num(ext.faults)),
        Property::Image => ext
            .image
            .map(|(len, crc)| WireValue::Identity(Service91Identity::Image(len, crc))),
        Property::Firmware => Some(WireValue::Identity(Service91Identity::firmware_version(
            ext.version,
        ))),
        Property::Uid => ext
            .uid
            .map(|uid| WireValue::Identity(Service91Identity::Uid(uid))),
        Property::LastStop => Some(WireValue::Identity(Service91Identity::LastStop(
            ext.last_stop,
        ))),
        Property::Serial => ext
            .sensor_serial
            .map(|words| WireValue::Identity(Service91Identity::SensorSerial(words))),
        Property::Kind => ext
            .sensor_kind
            .map(|header| WireValue::Identity(Service91Identity::SensorKind(header))),
        Property::Tvoc => ext.tvoc_ppb.map(WireValue::Num),
        Property::EstimatedTvoc => ext.estimated_tvoc_ppb.map(WireValue::Num),
        // The v1 air transport is independent of the Auto response policy.
        Property::AirPolicy => Some(WireValue::Num(AIR_POLICY)),
        Property::Carbon => ext
            .filter_has_carbon
            .map(|value| WireValue::Num(value.into())),
        Property::CurveState => ext.curve.map(WireValue::Csv),
        field => ext.particles.get(field).map(WireValue::Num),
    }
    .ok_or(crate::code::FAILED)
}

/// Read-only, quoted identities shared by both MIIO encoders. Keeping the
/// binary fields until transmission avoids a second text buffer on the MCU.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Service91Identity {
    /// 91:4, length and CRC-32 of the running image.
    Image(u32, u32),
    /// 91:5, major, minor, patch and build.
    Version(u16, u16, u16, u32),
    /// 91:6, MCU unique identifier.
    Uid([u8; 12]),
    /// 91:7, reason for the last restart and retained fault information.
    LastStop(LastStop),
    /// 91:13, particle sensor serial in wire order.
    SensorSerial([u16; 5]),
    /// 91:14, the format header of the particle sensor.
    SensorKind(u8),
}

impl Service91Identity {
    /// Keep all 91:5 fields together until the shared wire encoder writes them.
    #[must_use]
    pub const fn firmware_version((major, minor, patch, build): (u16, u16, u16, u32)) -> Self {
        Self::Version(major, minor, patch, build)
    }
    /// Write one complete quoted value. Discard the partial bytes on failure.
    #[must_use]
    pub fn encode(self, out: &mut [u8]) -> Option<usize> {
        let mut writer = Writer::new(out);
        self.write(&mut writer).ok()?;
        Some(writer.len())
    }

    pub(crate) fn write(self, writer: &mut Writer<'_>) -> Result<(), ()> {
        writer.byte(b'"')?;
        match self {
            Self::Image(len, crc) => {
                writer.u32(len)?;
                writer.byte(b',')?;
                hex_fixed(writer, &crc.to_be_bytes())?;
            }
            Self::Version(major, minor, patch, build) => {
                writer.u16(major)?;
                writer.byte(b'.')?;
                writer.u16(minor)?;
                writer.byte(b'.')?;
                writer.u16(patch)?;
                writer.byte(b'+')?;
                hex_fixed(writer, &build.to_be_bytes())?;
            }
            Self::LastStop(last) => {
                writer.u16(last.cause.into())?;
                match last.note {
                    Some((step, reason)) => {
                        writer.byte(b',')?;
                        writer.u16(step.into())?;
                        writer.byte(b',')?;
                        writer.u16(reason.into())?;
                    }
                    None => writer.str(",-,-")?,
                }
            }
            Self::SensorKind(header) => {
                writer.byte(b'H')?;
                hex_fixed(writer, &[header])?;
            }
            Self::Uid(bytes) => hex_fixed(writer, &bytes)?,
            Self::SensorSerial(words) => {
                for word in words {
                    hex_fixed(writer, &word.to_be_bytes())?;
                }
            }
        }
        writer.byte(b'"')
    }
}

pub use access::PARTICLE_REPORT_IDS;
/// Fields of 91:30 that change on their own and are read by GET, not reported.
const CURVE_RUNNING: usize = 3;
/// Extension version answered at 91:1.
pub const EXTENSION_VERSION: u16 = 1;

/// Control policy revision, independent of the air transport version.
pub const AIR_POLICY: u16 = 2;

/// Fresh numeric particle fields for both GET and `range_get`. Sensor identity
/// survives a measurement gap and is kept separately.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ParticleWords {
    /// 91:10, H42 PM1.0 in µg/m³ or the H44 compatibility word at offset 4.
    pub pm1: Option<u16>,
    /// 91:11, H42 PM10 in µg/m³ or the H44 compatibility word at offset 8.
    /// Matter treats both as PM10. The H44 mass interpretation is provisional.
    pub pm10: Option<u16>,
    /// 91:12, speed of the particle sensor's own fan.
    pub sensor_fan: Option<u16>,
    /// 91:15, fresh unitless coarse index, independent of the factory schema.
    pub coarse: Option<u16>,
}

impl ParticleWords {
    /// Resolve a numeric channel. A measured zero is distinct from an absent field.
    #[must_use]
    pub const fn get(&self, field: access::Property) -> Option<u16> {
        use access::Property;
        match field {
            Property::Pm1 => self.pm1,
            Property::Pm10 => self.pm10,
            Property::SensorFan => self.sensor_fan,
            Property::Coarse => self.coarse,
            _ => None,
        }
    }
}

/// Service 91 values (`docs/protocols/service-91/README.md` §3). `None` is answered [`crate::code::FAILED`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Service91 {
    /// 91:2, capability bits ([`capabilities`]).
    pub capabilities: u16,
    /// 91:3, one bit per fault code.
    pub faults: u16,
    /// 91:4, length and CRC-32 of the running image.
    pub image: Option<(u32, u32)>,
    /// 91:5, major, minor, patch and build.
    pub version: (u16, u16, u16, u32),
    /// 91:6, the MCU's 96-bit unique id.
    pub uid: Option<[u8; 12]>,
    /// 91:7, how the start before this one ended.
    pub last_stop: LastStop,
    /// Current, unexpired values from the particle sensor.
    pub particles: ParticleWords,
    /// 91:13, serial number of the particle sensor.
    pub sensor_serial: Option<[u16; 5]>,
    /// 91:14, header byte of the particle sensor's frames, which names its kind.
    pub sensor_kind: Option<u8>,
    /// 91:16, native local TVOC concentration from the sensor in ppb.
    pub tvoc_ppb: Option<u16>,
    /// 91:17, response-equivalent estimate when only a local index is available.
    pub estimated_tvoc_ppb: Option<u16>,
    /// 91:63, the live Auto policy for the installed filter.
    pub filter_has_carbon: Option<bool>,
    /// 91:30, the curve state; `None` stands for an absent optional field (`-`).
    pub curve: Option<[Option<i32>; CURVE_FIELDS]>,
}

/// How the previous run of the controller ended (91:7).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LastStop {
    /// Why it started: 0 power or reset pin, 1 software, 3 watchdog.
    pub cause: u8,
    /// Retained loop step and stop reason. See purifier-core/src/boot.rs
    /// for the wire values. Reason 4 is reserved for earlier host timeouts
    /// and 5 marks an update handoff. Absent without reset retention.
    pub note: Option<(u8, u8)>,
}

/// Capability bits of 91:2.
pub mod capabilities {
    /// 91:20, the pairing code.
    pub const PAIRING_CODE: u16 = 1;
    /// 91:30–91:33, the curves.
    pub const CURVES: u16 = 2;
    /// 91:10 and 91:11.
    pub const PM1_PM10: u16 = 4;
    /// 91:12.
    pub const SENSOR_FAN: u16 = 8;
    /// 91:13.
    pub const SENSOR_SERIAL: u16 = 16;
    /// 91:20 with a timeout only: a window opened without a code to show.
    pub const WINDOW_INDICATOR: u16 = 32;
    /// 91:21, identify.
    pub const IDENTIFY: u16 = 64;
    /// 91:40–46, particle diagnostics. This bit grants no UART privileges.
    pub const PARTICLE_DIAGNOSTICS: u16 = 128;
    /// 91:50–59, private observations for cooperative Auto.
    pub const EXTERNAL_AIR: u16 = 256;
    /// `range_get 91 62`, separate read and write domains for a property.
    pub const PROPERTY_RANGES: u16 = 512;
    /// 91:63 readback for the private 91:57 activated-carbon setting.
    pub const FILTER_CARBON: u16 = 1024;
    /// 91:31 selector 2 applies the Custom quintic response to the Auto slot.
    pub const CUSTOM_BEZIER: u16 = 2048;
}

/// The service 91 values a `properties_changed` carries, each `None` when it is not sent.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Service91Report {
    pub(crate) faults: Option<u16>,
    pub(crate) pm1: Option<u16>,
    pub(crate) pm10: Option<u16>,
    /// The curve state without its running values.
    pub(crate) curve: Option<[Option<i32>; CURVE_FIELDS]>,
}

impl Service91 {
    pub(crate) fn report(&self) -> Service91Report {
        Service91Report {
            faults: Some(self.faults),
            pm1: self.particles.pm1,
            pm10: self.particles.pm10,
            curve: self.curve.map(|mut fields| {
                let start = CURVE_FIELDS.saturating_sub(CURVE_RUNNING);
                for field in fields.iter_mut().skip(start) {
                    *field = None;
                }
                fields
            }),
        }
    }
}

/// Take the values of `sent` into `into`.
pub(crate) fn service91_merge(into: &mut Service91Report, sent: Service91Report) {
    if sent.faults.is_some() {
        into.faults = sent.faults;
    }
    if sent.pm1.is_some() {
        into.pm1 = sent.pm1;
    }
    if sent.pm10.is_some() {
        into.pm10 = sent.pm10;
    }
    if sent.curve.is_some() {
        into.curve = sent.curve;
    }
}
