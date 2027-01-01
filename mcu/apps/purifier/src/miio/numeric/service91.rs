//! GET values in the numeric adapter. For 91:5 follow Property::Firmware
//! to FwVersion::running in mcu/crates/link-service/src/firmware_version.rs.
//! The property map lives in mcu/crates/miio-device/src/service91/access.rs.
use super::{Appliance, Numeric, Projection, Property, Value, access, code};
use Value::Int;
use miio_device::{EXTENSION_VERSION, Service91Identity};

impl<B: Projection> Appliance<Numeric<B>> {
    // Keep the numeric reply compact. The descriptor and permissions are
    // shared with service91_value in mcu/crates/miio-device/src/service91.rs.
    pub(super) fn read_extension(&self, p: u16) -> Result<Value, i32> {
        Ok(match access::read(p, self.facilities().base_mask())? {
            Property::Version => Int(EXTENSION_VERSION.into()),
            Property::Capabilities => Int(self.capability_mask().into()),
            Property::CurveState => Value::Curve(
                link_service::curve_record(&self.ctl, self.io.demand.telemetry),
                self.io.curve_epoch,
            ),
            Property::AirPolicy => Int(miio_device::AIR_POLICY.into()),
            Property::Carbon => Int(self.io.telemetry.filter_has_carbon.into()),
            Property::Faults => Int(self.faults().into()),
            Property::Image => {
                let (len, crc) = self.io.image.ok_or(code::FAILED)?;
                Value::Identity(Service91Identity::Image(len, crc))
            }
            Property::Firmware => {
                let version = link_service::FwVersion::running();
                Value::Identity(Service91Identity::firmware_version(version.fields()))
            }
            Property::LastStop => {
                Value::Identity(Service91Identity::LastStop(miio_device::LastStop {
                    cause: self.io.reset_cause,
                    note: None,
                }))
            }
            Property::Serial => Value::Identity(Service91Identity::SensorSerial(
                self.io.sensors.particles.serial.ok_or(code::FAILED)?,
            )),
            Property::Kind => Value::Identity(Service91Identity::SensorKind(
                self.io.sensors.particles.kind.ok_or(code::FAILED)?,
            )),
            field => Int(self.particle_words().get(field).ok_or(code::FAILED)?.into()),
        })
    }
}
