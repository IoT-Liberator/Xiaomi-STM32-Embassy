//! Segment panel radio dispatch and MIoT properties. The numeric protocol
//! shares a session with the private air commands in `air`. For an ordinary
//! SET, follow `receive_radio` to `Identity::respond` in the miot-session
//! crate's `src/identity.rs`. Its sibling `numeric.rs` calls `write_numeric`
//! here. See `contact_in_each_mode` in sim/cortexsim/tests/segmented/motor.rs
//! for the interlock after an accepted power request.
mod air;
mod range;
pub(crate) mod telemetry;
use super::{Appliance, Mode, Numeric, Polling, Request};
use Value::{Bool, Int};
use miio_device::{EXTENSION_SERVICE, EXTENSION_VERSION, PEER_LOST_MS, Service91Identity};
use miot_session::{
    Fields, Frame, Identity, Link, Properties, ReportPlan, Reports, Value, code, session::Endpoint,
};
use purifier_profiles::segmented::PropertyLayout;

impl Polling {
    /// Dispatch numeric and companion requests through the same radio session.
    #[inline(never)]
    pub fn receive_radio(
        &mut self,
        link: &mut Link,
        reports: &mut Reports<Appliance<Numeric>>,
        byte: u8,
        now: u64,
        unit: &mut Appliance<Numeric>,
    ) -> Option<Frame> {
        reports.receive_with(link, byte, now, unit, |id, unit, line, command| {
            if command.starts_with("air_") || command == "get_properties 91 50" {
                return self.air_reply(unit, command, now);
            }
            if let Some(query) = miio_device::range::parse(command) {
                return unit.range_reply(query);
            }
            id.respond(unit, line, command)
        })
    }
}

impl Appliance<Numeric> {
    pub(super) fn indexed(&self) -> bool {
        self.io.board.protocol.properties == PropertyLayout::Indexed
    }

    fn brightness_max(&self) -> i32 {
        self.io.board.speeds.brightness_max.into()
    }

    fn favorite_level_max(&self) -> i32 {
        self.io.board.speeds.favorite_rpm.len() as i32 - 1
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
            th_fault: self.io.board.climate.is_some()
                && now.saturating_sub(self.io.sensors.last_climate_ms)
                    >= u64::from(TH_STALE_MS.get()),
            ..Default::default()
        })
    }

    fn request(&mut self, request: Request) -> Result<(), i32> {
        self.ctl
            .apply(request)
            .map(|_| ())
            .map_err(|_| code::BAD_VALUE)
    }

    /// Reuse the same per-field ownership as Controller::restore_untouched.
    pub fn can_restore_setting(&self, setting: purifier_core::Setting) -> bool {
        self.ctl.untouched(setting)
    }

    /// The display unit lives outside the motor controller.
    pub fn can_restore_unit(&self) -> bool {
        !self.io.panel.temperature_unit_requested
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
            model: self.io.board.protocol.radio_id,
            version: self.io.board.protocol.stock_version,
            ble: self.io.board.protocol.ble,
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

impl Properties for Appliance<Numeric> {
    fn model(&self) -> &'static str {
        self.io.board.protocol.radio_id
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
        if self.io.extension_until > now_ms {
            self.io.extension_until = now_ms.saturating_add(PEER_LOST_MS);
        }
    }

    fn read_completed(&mut self, ids: &[(u16, u16)]) {
        if ids.contains(&(EXTENSION_SERVICE, 1)) {
            if !self.extension_active() {
                self.invalidate_particle_reports();
            }
            self.io.extension_until = self.io.telemetry.now_ms.saturating_add(PEER_LOST_MS);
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
            (3, 4) if self.io.telemetry.warming => Ok(Int(20)),
            (11, 4) if self.indexed() => Ok(Int(self.io.telemetry.last_countdown_set.into())),
            _ => self.read_numeric(s, p),
        }
    }
    fn take_event(&mut self) -> Option<(u16, u16)> {
        self.io.event.take()
    }
    fn read_numeric(&self, s: u16, p: u16) -> Result<Value, i32> {
        let settings = self.settings();
        let indexed = self.indexed();
        Ok(match (s, p) {
            (EXTENSION_SERVICE, 1) => Int(EXTENSION_VERSION.into()),
            (EXTENSION_SERVICE, 2) => Int(i32::from(
                miio_device::capabilities::EXTERNAL_AIR
                    | miio_device::capabilities::CURVES
                    | miio_device::capabilities::IDENTIFY
                    | miio_device::range::CAPABILITY
                    | self.io.sensors.particles.capabilities(),
            )),
            (EXTENSION_SERVICE, 30) => Value::Curve(
                link_service::curve_record(&self.ctl, self.io.demand.telemetry),
                self.io.curve_epoch,
            ),
            (EXTENSION_SERVICE, 60) => Int(miio_device::AIR_POLICY.into()),
            (EXTENSION_SERVICE, 3) => Int(self.faults().into()),
            (EXTENSION_SERVICE, 4) => {
                let (len, crc) = self.io.image.ok_or(code::FAILED)?;
                Value::Identity(Service91Identity::Image(len, crc))
            }
            (EXTENSION_SERVICE, 5) => {
                let fw = link_service::FwVersion::running(None);
                Value::Identity(Service91Identity::Version(
                    fw.major, fw.minor, fw.patch, fw.build,
                ))
            }
            (EXTENSION_SERVICE, 7) => {
                Value::Identity(Service91Identity::LastStop(miio_device::LastStop {
                    cause: self.io.reset_cause,
                    note: None,
                }))
            }
            (EXTENSION_SERVICE, 13) => Value::Identity(Service91Identity::SensorSerial(
                self.io.sensors.particles.serial.ok_or(code::FAILED)?,
            )),
            (EXTENSION_SERVICE, 14) => Value::Identity(Service91Identity::SensorKind(
                self.io.sensors.particles.kind.ok_or(code::FAILED)?,
            )),
            (EXTENSION_SERVICE, 10..=12 | 15) => {
                let value = match p {
                    10 => self.io.sensors.particles.pm1,
                    11 => self.io.sensors.particles.pm10,
                    12 => self.io.sensors.particles.fan,
                    _ => self.io.sensors.coarse.map(|v| u16::from(v.get())),
                };
                Int(value.ok_or(code::FAILED)?.into())
            }
            (EXTENSION_SERVICE, _) if miio_device::service91_listed(p) => return Err(code::FAILED),
            (2, 1) => Bool(settings.power),
            (2, 2) if indexed => Int(if self.io.motor.stalled { 2 } else { 0 }),
            (2, 2) => Value::Text("null"),
            (2, 4) => Int(match settings.mode {
                Mode::Sleep => 1,
                Mode::Favorite => 2,
                _ => 0,
            }),
            (3, 4) => Int(self.io.sensors.pm.ok_or(code::FAILED)?.1.into()),
            (3, 1) if indexed => Int(self.io.sensors.climate.ok_or(code::FAILED)?.1.into()),
            (3, 7) if indexed => Int(self.io.sensors.climate.ok_or(code::FAILED)?.0.into()),
            (4, 1) => Int(self.io.usage.remaining(indexed)),
            (4, 3) => Int(self.io.usage.elapsed(indexed)),
            (4, 4) if indexed => Int((291 - self.io.usage.elapsed(true)).max(0)),
            (6, 1) => Bool(settings.buzzer),
            (7, 1) if !indexed => Bool(self.io.panel.display_enabled),
            (7, 2) if !indexed => Int(settings.brightness.into()),
            (8, 1) => Bool(settings.child_lock),
            (9, 1) => Int(self.io.telemetry.rpm.into()),
            (9, 4) if !indexed => Int(self.io.telemetry.countdown as i32),
            (9, 10) if indexed => Int(self.io.telemetry.country),
            (11, 4) if indexed => Int(self.io.telemetry.countdown as i32),
            (9, 3) if !indexed => Int(self.ctl.favorite_rpm().ok_or(code::FAILED)?.0.into()),
            (9, 11) if indexed => Int(settings.favorite_level.into()),
            (13, 2) if indexed => Int(settings.brightness.into()),
            (14, 1) if indexed => Int(self.io.panel.temperature_unit.into()),
            _ => {
                return Err(if indexed {
                    code::UNKNOWN
                } else {
                    code::BAD_VALUE
                });
            }
        })
    }
    fn write_text(&mut self, s: u16, p: u16, text: &[u8]) -> Result<(), i32> {
        if s != EXTENSION_SERVICE || !(31..=33).contains(&p) {
            return self.write_numeric(s, p, Value::Unsupported);
        }
        let was_on = self.settings().power;
        let ready = self.ctl.curve_ready();
        let status = link_service::apply_curve_write(
            &mut self.ctl,
            p,
            text,
            ready,
            !self.io.motor.open && !self.io.motor.stalled,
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
        let indexed = self.indexed();
        match (s, p, value) {
            (EXTENSION_SERVICE, 21, Int(seconds))
                if (0..=i32::from(link_service::IDENTIFY_MAX_S)).contains(&seconds) =>
            {
                let now = self.io.telemetry.now_ms;
                self.io.panel.identify.start(now, seconds as u32);
                self.io.host_seen_ms = now;
                self.io.panel.identify_chirp = seconds != 0;
                return Ok(());
            }
            (EXTENSION_SERVICE, 21 | 31..=33, _) => return Err(code::BAD_VALUE),
            (EXTENSION_SERVICE, 50..=59, _) => return Err(code::FAILED),
            (EXTENSION_SERVICE, _, _)
                if miio_device::service91_listed(p) && !miio_device::service91_writable(p) =>
            {
                return Err(code::NOT_WRITABLE);
            }
            (2, 1, Bool(on)) => self.power(on),
            (2, 4, Int(0)) => self.request(Request::SetMode(Mode::Auto))?,
            (2, 4, Int(1)) => self.request(Request::SetMode(Mode::Sleep))?,
            (2, 4, Int(2)) => self.request(Request::SetMode(Mode::Favorite))?,
            (6, 1, Bool(b)) => self.request(Request::SetBuzzer(b))?,
            (7, 1, Bool(b)) if !indexed => self.io.panel.display_enabled = b,
            (7, 2, Int(v)) if !indexed && (0..=self.brightness_max()).contains(&v) => {
                self.request(Request::SetBrightness(v as u8))?
            }
            (8, 1, Bool(b)) => self.request(Request::SetChildLock(b))?,
            (9, 3, Int(v)) if !indexed && crate::DIRECT_FAVORITE_RPM.contains(&v) => {
                self.request(Request::SetFavoriteRpm(v as u16))?
            }
            (9, 11, Int(v)) if indexed && (0..=self.favorite_level_max()).contains(&v) => {
                self.request(Request::SetFavoriteLevel(v as u8))?
            }
            (13, 2, Int(v)) if indexed && (0..=self.brightness_max()).contains(&v) => {
                self.request(Request::SetBrightness(v as u8))?;
                self.io.panel.wake_display = false;
            }
            (14, 1, Int(v @ 1..=2)) if indexed => {
                self.io.panel.temperature_unit = v as u8;
                self.io.panel.temperature_unit_requested = true;
            }
            (9, 4, Int(value @ 0..)) if !indexed => self.set_countdown(value as u32),
            (11, 4, Int(value @ 0..=65535)) if indexed => {
                self.set_countdown(value as u32);
            }
            // The region comes from the radio even after a successful SET.
            (9, 10, Int(value)) if indexed && REGIONS.iter().any(|(_, id)| value == *id) => {}
            (9, 10, _) | (11, 4, _) if indexed => return Err(code::BAD_VALUE),
            (4, 3, _) if indexed => return Err(code::NOT_WRITABLE),
            (4, 3, _) | (9, 10 | 11, _) | (11, 4, _) if !indexed => return Err(code::NO_HANDLER),
            (2, 4, _) | (9, 11, _) if indexed => return Err(code::BAD_VALUE),
            _ => return Err(code::UNKNOWN),
        }
        Ok(())
    }
    fn action(&mut self, s: u16, a: u16) -> Result<(), i32> {
        if !self.indexed() {
            return Err(code::NO_HANDLER);
        }
        match (s, a) {
            (2, 1) => self.power(!self.settings().power),
            (4, 1) => self.io.usage.reset(),
            (9, 1) => self.cycle_mode(),
            _ => return Err(code::UNKNOWN),
        }
        Ok(())
    }
}
