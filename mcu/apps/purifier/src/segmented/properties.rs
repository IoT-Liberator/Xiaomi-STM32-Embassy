//! MIoT properties observed on the two segment display families.
use super::{Controller, Mode};
use Value::{Bool, Int};
use miot_session::{Fields, Properties, Value, code};

impl Properties for Controller {
    fn model(&self) -> &'static str {
        self.board.radio_id
    }
    fn set_cloud(&mut self, state: bool) {
        self.cloud = state;
    }
    fn report_fields(&self) -> Fields {
        if self.indexed() && !self.cloud {
            return &[];
        }
        &[
            (2, 1),
            (2, 2),
            (2, 4),
            (3, 4),
            (6, 1),
            (7, 2),
            (8, 1),
            (9, 3),
            (9, 11),
            (13, 2),
        ]
    }
    fn take_event(&mut self) -> Option<(u16, u16)> {
        if self.indexed() && !self.cloud {
            self.event = None;
        }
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
            (4, 1) if self.filter_reset => Int(100),
            (4, 3) if self.filter_reset => Int(0),
            (4, 4) if self.filter_reset && indexed => Int(291),
            (6, 1) => Bool(settings.buzzer),
            (7, 1) if !indexed => Bool(self.display_enabled),
            (7, 2) if !indexed => Int(settings.brightness.into()),
            (8, 1) => Bool(settings.child_lock),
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
            (9, 11, _) if !indexed => return Err(code::NO_HANDLER),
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
