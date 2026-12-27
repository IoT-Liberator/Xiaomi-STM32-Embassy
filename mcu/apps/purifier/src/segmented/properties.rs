//! MIoT properties observed on the two segment display families.
use super::{Controller, Mode};
use Value::{Bool, Int};
use miot_session::{Fields, Properties, ReportPlan, Value, code};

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

impl Properties for Controller {
    fn model(&self) -> &'static str {
        self.board.radio_id
    }
    fn set_cloud(&mut self, state: bool) {
        self.network(state);
    }
    fn set_country(&mut self, code: &str) {
        self.telemetry.country = REGIONS
            .iter()
            .find(|(region, _)| *region == code)
            .map_or(0, |(_, value)| *value);
    }
    fn report_fields(&self) -> Fields {
        self.notifications()
    }
    fn report_plan(&self, confirmed: &Self) -> Option<ReportPlan> {
        self.notification_plan(confirmed)
    }
    fn report_value(&self, s: u16, p: u16) -> Result<Value, i32> {
        match (s, p) {
            (1, 5) if self.indexed() => Ok(Value::Text("")),
            (3, 4) if self.telemetry.warming => Ok(Int(20)),
            (11, 4) if self.indexed() => Ok(Int(self.telemetry.last_countdown_set.into())),
            _ => self.read_numeric(s, p),
        }
    }
    fn take_event(&mut self) -> Option<(u16, u16)> {
        self.event.take()
    }
    fn read_numeric(&self, s: u16, p: u16) -> Result<Value, i32> {
        let settings = self.settings;
        let indexed = self.indexed();
        Ok(match (s, p) {
            (2, 1) => Bool(settings.power),
            (2, 2) if indexed => Int(if self.stalled { 2 } else { 0 }),
            (2, 2) => Value::Text("null"),
            (2, 4) => Int(match settings.mode {
                Mode::Sleep => 1,
                Mode::Favorite => 2,
                _ => 0,
            }),
            (3, 4) => Int(self.pm.ok_or(code::FAILED)?.into()),
            (3, 1) if indexed => Int(self.climate.ok_or(code::FAILED)?.1.into()),
            (3, 7) if indexed => Int(self.climate.ok_or(code::FAILED)?.0.into()),
            // Volatile defaults from a blank simulated EEPROM.
            (4, 1) => Int(if indexed && !self.filter_reset {
                0
            } else {
                100
            }),
            (4, 3) => Int(if indexed && !self.filter_reset {
                1000
            } else {
                0
            }),
            (4, 4) if indexed => Int(if self.filter_reset { 291 } else { 0 }),
            (6, 1) => Bool(settings.buzzer),
            (7, 1) if !indexed => Bool(self.display_enabled),
            (7, 2) if !indexed => Int(settings.brightness.into()),
            (8, 1) => Bool(settings.child_lock),
            (9, 1) => Int(self.telemetry.rpm.into()),
            (9, 4) if !indexed => Int(self.telemetry.countdown as i32),
            (9, 10) if indexed => Int(self.telemetry.country),
            (11, 4) if indexed => Int(self.telemetry.countdown as i32),
            (9, 3) if !indexed => Int(self.favorite_rpm.into()),
            (9, 11) if indexed => Int(settings.favorite_level.into()),
            (13, 2) if indexed => Int(settings.brightness.into()),
            (14, 1) if indexed => Int(self.temperature_unit.into()),
            _ => {
                return Err(if indexed {
                    code::UNKNOWN
                } else {
                    code::BAD_VALUE
                });
            }
        })
    }
    fn write_numeric(&mut self, s: u16, p: u16, value: Value) -> Result<(), i32> {
        let indexed = self.indexed();
        match (s, p, value) {
            (2, 1, Bool(on)) => self.power(on),
            (2, 4, Int(0)) => self.settings.mode = Mode::Auto,
            (2, 4, Int(1)) => self.settings.mode = Mode::Sleep,
            (2, 4, Int(2)) => self.settings.mode = Mode::Favorite,
            (6, 1, Bool(b)) => self.settings.buzzer = b,
            (7, 1, Bool(b)) if !indexed => self.display_enabled = b,
            (7, 2, Int(v @ 0..=8)) if !indexed => self.settings.brightness = v as u8,
            (8, 1, Bool(b)) => self.settings.child_lock = b,
            (9, 3, Int(v @ 300..=2200)) if !indexed => self.favorite_rpm = v as u16,
            (9, 11, Int(v @ 0..=14)) if indexed => self.settings.favorite_level = v as u8,
            (13, 2, Int(v @ 0..=2)) if indexed => {
                self.settings.brightness = v as u8;
                self.wake_display = false;
            }
            (14, 1, Int(v @ 1..=2)) if indexed => self.temperature_unit = v as u8,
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
            (2, 1) => self.power(!self.settings.power),
            (4, 1) => self.filter_reset = true,
            (9, 1) => self.cycle_mode(),
            _ => return Err(code::UNKNOWN),
        }
        Ok(())
    }
}
