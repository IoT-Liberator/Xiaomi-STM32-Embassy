//! Numeric MIoT properties on the polled UART path. The byte entry point
//! is `Polling::service_radio` in `../mod.rs`. For the buffered GET and SET
//! handlers see `mcu/crates/miio-device/src/device/downlink.rs`.
//! `Identity::respond` in `mcu/crates/miot-session/src/identity.rs` delegates
//! numeric property access to `read_numeric` and `write_numeric` below.
mod air;
mod range;
pub(crate) mod telemetry;
use crate::numeric::Projection;
use crate::{Appliance, Numeric};
use Value::{Bool, Int};
use miio_device::{
    EXTENSION_SERVICE, EXTENSION_VERSION, PEER_LOST_MS, Service91Identity,
    service91_access::{self as access, Facilities, Property},
};
use miot_session::{Fields, Identity, Properties, ReportPlan, Value, code};
use purifier_profiles::numeric::{PropertyLayout, address};
use purifier_profiles::storage::Preference;

const fn display_property(id: (u16, u16)) -> bool {
    matches!(
        id,
        address::DISPLAY_ENABLE
            | address::DIRECT_BRIGHTNESS
            | address::INDEXED_BRIGHTNESS
            | address::UNITS
    )
}

impl<B: Projection> Properties for Appliance<Numeric<B>> {
    fn read_numeric(&self, s: u16, p: u16) -> Result<Value, i32> {
        if !self.has_display() && display_property((s, p)) {
            return Err(code::NOT_FOUND);
        }
        #[cfg(any(feature = "board", test))]
        if B::FACTORY && s == EXTENSION_SERVICE && p != miio_device::FIRMWARE_VERSION_PIID {
            return Err(code::NOT_FOUND);
        }
        if s == EXTENSION_SERVICE {
            return self.read_extension(p);
        }
        let settings = self.settings();
        let indexed = self.indexed();

        Ok(match (s, p) {
            address::POWER => Bool(settings.power),
            address::FAULT if indexed => Int(if self.io.motor.stalled { 2 } else { 0 }),
            address::FAULT => Value::Text("null"),
            address::MODE => Int(self
                .preference(Preference::Mode)
                .ok_or(code::FAILED)?
                .into()),
            address::PM25 => Int(self.io.sensors.pm.ok_or(code::FAILED)?.1.into()),
            address::HUMIDITY if indexed => {
                Int(self.io.sensors.climate.ok_or(code::FAILED)?.1.into())
            }
            address::TEMPERATURE if indexed => {
                Int(self.io.sensors.climate.ok_or(code::FAILED)?.0.into())
            }
            address::FILTER_LIFE => Int(i32::from(
                self.io
                    .filter_lifetime()
                    .remaining_percent(self.filter_seconds()?),
            )),
            address::FILTER_HOURS => Int(self.filter_elapsed(indexed)?),
            address::FILTER_DAYS if indexed => {
                // Factory subtracts whole elapsed days from whole rated days.
                let rated = i32::from(self.io.filter_lifetime().whole_days());
                Int((rated - self.filter_elapsed(true)?).max(0))
            }
            address::BUZZER => Bool(settings.buzzer),
            address::DISPLAY_ENABLE if !indexed => Bool(self.io.panel.display_enabled),
            address::DIRECT_BRIGHTNESS if !indexed => Int(settings.brightness.into()),
            address::CHILD_LOCK => Bool(settings.child_lock),
            address::MOTOR_RPM => Int(self.io.telemetry.rpm.into()),
            address::DIRECT_COUNTDOWN if !indexed => Int(self.io.telemetry.countdown as i32),
            address::COUNTRY if indexed => Int(self.io.telemetry.country),
            address::INDEXED_COUNTDOWN if indexed => Int(self.io.telemetry.countdown as i32),
            address::FAVORITE_RPM if !indexed => Int(self
                .preference(Preference::FavoriteRpm)
                .ok_or(code::FAILED)?
                .into()),
            address::FAVORITE_LEVEL if indexed => Int(settings.favorite_level.into()),
            address::INDEXED_BRIGHTNESS if indexed => Int(settings.brightness.into()),
            address::UNITS if indexed => Int(self.io.panel.temperature_unit.into()),
            _ => {
                return Err(if indexed {
                    code::UNKNOWN
                } else {
                    code::BAD_VALUE
                });
            }
        })
    }

    fn model(&self) -> &'static str {
        self.io.protocol().radio_id
    }
    fn set_cloud(&mut self, state: bool) {
        self.network(state);
    }
    fn set_country(&mut self, code: &str) {
        self.io.telemetry.country = REGIONS
            .iter()
            .find(|(region, _)| *region == code)
            .map_or(0, |(_, value)| *value);
    }
    fn downlink(&mut self, now_ms: u64) {
        self.io.host_seen_ms = now_ms;
        // A complete downlink can renew a live peer only. Disarm before
        // dispatch so a private read cannot use the previous control tick.
        self.io.extension_until = if self.io.extension_until > now_ms {
            now_ms.saturating_add(PEER_LOST_MS)
        } else {
            0
        };
    }

    fn read_completed(&mut self, ids: &[(u16, u16)]) {
        #[cfg(any(feature = "board", test))]
        if B::FACTORY {
            return;
        }
        if ids.contains(&(EXTENSION_SERVICE, 1)) {
            if !self.extension_active() {
                self.invalidate_particle_reports();
            }
            let now = self.io.telemetry.now_ms;
            self.io.extension_until = now.saturating_add(PEER_LOST_MS);
        }
    }

    fn report_fields(&self) -> Fields {
        self.notifications()
    }
    fn report_plan(&self, confirmed: &Self) -> Option<ReportPlan> {
        self.notification_plan(confirmed)
    }
    fn report_value(&self, s: u16, p: u16) -> Result<Value, i32> {
        match (s, p) {
            (EXTENSION_SERVICE, _) if !self.extension_active() => Err(code::FAILED),
            (1, 5) if self.indexed() => Ok(Value::Text("")),
            address::PM25 if self.io.telemetry.warming => Ok(Int(20)),
            address::INDEXED_COUNTDOWN if self.indexed() => {
                Ok(Int(self.io.telemetry.last_countdown_set.into()))
            }
            _ => self.read_numeric(s, p),
        }
    }
    fn take_event(&mut self) -> Option<(u16, u16)> {
        self.io.event.take()
    }
    fn write_text(&mut self, s: u16, p: u16, text: &[u8]) -> Result<(), i32> {
        #[cfg(any(feature = "board", test))]
        if B::FACTORY {
            return Err(code::NOT_FOUND);
        }
        if s != EXTENSION_SERVICE || access::property(p) != Property::Curve {
            return self.write_numeric(s, p, Value::Unsupported);
        }
        let was_on = self.settings().power;
        let ready = self.ctl.curve_ready();
        let status = link_service::apply_curve_write(
            &mut self.ctl,
            p,
            text,
            ready,
            link_service::StartInterlock {
                contact_open: self.io.motor.open,
                latched: self.io.motor.stalled,
            },
        );
        if status != code::OK {
            return Err(status);
        }
        if p == 31 {
            self.io.curve_epoch = self.io.curve_epoch.wrapping_add(1);
        } else {
            let on = self.settings().power;
            self.power_effects(was_on != on);
        }
        self.io.demand.invalidate();
        Ok(())
    }

    fn write_numeric(&mut self, s: u16, p: u16, value: Value) -> Result<(), i32> {
        #[cfg(any(feature = "board", test))]
        if B::FACTORY {
            if s == EXTENSION_SERVICE {
                return Err(code::NOT_FOUND);
            }
            if (s, p) == address::POWER && value == Bool(true) && self.io.binding.refuses_power() {
                return Err(code::FAILED);
            }
        }

        if !self.has_display() && display_property((s, p)) {
            return Err(code::UNKNOWN);
        }
        if s == EXTENSION_SERVICE {
            let field = self.facilities().write(p)?;
            if let (Property::Identify, Int(seconds)) = (field, value)
                && (0..=i32::from(link_service::IDENTIFY_MAX_S)).contains(&seconds)
            {
                let now = self.io.telemetry.now_ms;
                self.io.panel.identify.start(now, seconds as u32);
                self.io.host_seen_ms = now;
                self.io.panel.identify_chirp = seconds != 0;
                return Ok(());
            }
            return Err(code::BAD_VALUE);
        }
        let indexed = self.indexed();
        match ((s, p), value) {
            (address::POWER, Bool(on)) => self.power(on),
            (address::MODE, Int(v @ 0..=2)) => self.set_preference(Preference::Mode, v as u16)?,
            (address::BUZZER, Bool(b)) => self.set_preference(Preference::Buzzer, b.into())?,
            (address::DISPLAY_ENABLE, Bool(b)) if !indexed => self.io.panel.display_enabled = b,
            (address::DIRECT_BRIGHTNESS, Int(v))
                if !indexed && (0..=self.brightness_max()).contains(&v) =>
            {
                self.set_preference(Preference::Brightness, v as u16)?
            }
            (address::CHILD_LOCK, Bool(b)) => {
                self.set_preference(Preference::ChildLock, b.into())?
            }
            (address::FAVORITE_RPM, Int(v))
                if !indexed && crate::DIRECT_FAVORITE_RPM.contains(&v) =>
            {
                self.set_preference(Preference::FavoriteRpm, v as u16)?
            }
            (address::FAVORITE_LEVEL, Int(v))
                if indexed && (0..=self.favorite_level_max()).contains(&v) =>
            {
                self.set_preference(Preference::FavoriteLevel, v as u16)?
            }
            (address::INDEXED_BRIGHTNESS, Int(v))
                if indexed && (0..=self.brightness_max()).contains(&v) =>
            {
                self.set_preference(Preference::Brightness, v as u16)?;
                self.io.panel.wake_display = false;
            }
            (address::UNITS, Int(v @ 1..=2)) if indexed => {
                self.set_preference(Preference::TemperatureUnit, v as u16)?
            }
            (address::DIRECT_COUNTDOWN, Int(value @ 0..)) if !indexed => {
                self.set_countdown(value as u32)
            }
            (address::INDEXED_COUNTDOWN, Int(value @ 0..=65535)) if indexed => {
                self.set_countdown(value as u32);
            }
            // The region comes from the radio even after a successful SET.
            (address::COUNTRY, Int(value))
                if indexed && REGIONS.iter().any(|(_, id)| value == *id) => {}
            (address::COUNTRY, _) | (address::INDEXED_COUNTDOWN, _) if indexed => {
                return Err(code::BAD_VALUE);
            }
            (address::FILTER_HOURS, _) if indexed => return Err(code::NOT_WRITABLE),
            (address::FILTER_HOURS, _)
            | (address::COUNTRY | address::FAVORITE_LEVEL, _)
            | (address::INDEXED_COUNTDOWN, _)
                if !indexed =>
            {
                return Err(code::NO_HANDLER);
            }
            (address::MODE, _) | (address::FAVORITE_LEVEL, _) if indexed => {
                return Err(code::BAD_VALUE);
            }
            _ => return Err(code::UNKNOWN),
        }
        Ok(())
    }
    fn action(&mut self, s: u16, a: u16) -> Result<(), i32> {
        if !self.indexed() {
            return Err(code::NO_HANDLER);
        }
        match (s, a) {
            (2, 1) => {
                let on = !self.settings().power;
                #[cfg(any(feature = "board", test))]
                if B::FACTORY && on && self.io.binding.refuses_power() {
                    return Err(code::FAILED);
                }
                self.power(on);
            }
            (4, 1) => {
                #[cfg(any(feature = "board", test))]
                if B::FACTORY && !self.io.binding.can_reset_filter() {
                    return Err(code::FAILED);
                }
                self.io.binding.reset_filter();
            }
            (9, 1) => self.cycle_mode(),
            _ => return Err(code::UNKNOWN),
        }
        Ok(())
    }
}

impl<B: Projection> Appliance<Numeric<B>> {
    // Keep the numeric reply compact. The descriptor and permissions are
    // shared with service91_value in mcu/crates/miio-device/src/service91.rs.
    fn read_extension(&self, p: u16) -> Result<Value, i32> {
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

    // Factory delegates extensions to HostLink. Only the complete local
    // implementation can advertise the independent air and curve handlers.
    fn facilities(&self) -> Facilities {
        Facilities {
            pairing_display: false,
            diagnostic_monitor: false,
            external_air: !B::FACTORY,
        }
    }

    fn capability_mask(&self) -> u16 {
        self.facilities().mask(
            self.ctl.curve_ready(),
            self.particle_words(),
            self.io.sensors.particles.serial.is_some(),
        )
    }

    fn filter_seconds(&self) -> Result<u32, i32> {
        self.io.binding.filter_seconds().ok_or(code::FAILED)
    }

    fn filter_elapsed(&self, indexed: bool) -> Result<i32, i32> {
        let seconds = self.filter_seconds()?;
        Ok(if indexed {
            (seconds / 86_400).min(1000) as i32
        } else {
            (seconds / 3600) as i32
        })
    }

    fn particle_words(&self) -> miio_device::ParticleWords {
        self.io
            .sensors
            .particles
            .words(self.io.sensors.coarse.map(|v| u16::from(v.get())))
    }

    pub(crate) fn indexed(&self) -> bool {
        self.io.protocol().properties == PropertyLayout::Indexed
    }

    fn brightness_max(&self) -> i32 {
        self.io.brightness_limit().unwrap_or(0).into()
    }

    fn favorite_level_max(&self) -> i32 {
        self.io.speeds().favorite_rpm.len() as i32 - 1
    }

    fn faults(&self) -> u16 {
        use purifier_core::freshness::{PM_STALE_MS, TH_STALE_MS};
        let now = self.io.telemetry.now_ms;
        link_service::fault_mask(&link_service::Snapshot {
            latched: self.io.motor.stalled,
            stall_backoff: self.io.motor.backoff,
            nvm_fault: self.io.storage_fault,
            pm_fault: now.saturating_sub(self.io.sensors.pm.map_or(0, |(at, _)| at))
                >= u64::from(PM_STALE_MS.get()),
            th_fault: self.io.has_climate()
                && now.saturating_sub(self.io.sensors.last_climate_ms)
                    >= u64::from(TH_STALE_MS.get()),
            ..Default::default()
        })
    }

    fn set_preference(&mut self, preference: Preference, value: u16) -> Result<(), i32> {
        self.apply_preference(preference, value)
            .then_some(())
            .ok_or(code::BAD_VALUE)
    }

    /// Startup supplies the length and CRC-32 of the application for GET 91:4.
    /// No identity is reported when the running image has no metadata.
    pub fn set_running_image(&mut self, len: u32, crc32: u32) {
        self.io.image = Some((len, crc32));
    }

    /// The factory revision remains part of the original radio handshake.
    /// GET 91:5 identifies our firmware independently of that protocol token.
    pub fn identity(&self) -> Identity {
        Identity {
            model: self.io.protocol().radio_id,
            version: self.io.protocol().stock_version,
            ble: self.io.protocol().ble,
        }
    }
}

// Region identifiers observed with both GET and SET. For example, the
// radio's UK token maps to 44, while GB is an unknown region.
const REGIONS: &[(&str, i32)] = &[
    ("US", 1),
    ("EU", 2),
    ("UK", 44),
    ("TH", 66),
    ("KR", 82),
    ("CN", 86),
    ("IN", 91),
    ("TW", 886),
];
