//! Bridge between the selected EEPROM schema and the controller's requested
//! settings. Fields decode independently, so an unrecognised value in one
//! field neither discards its neighbors nor causes it to be rewritten.
use super::{GESTURE_ENABLE, Layout, decode_four_mode, encode_four_mode};
use crate::Model;
use eeprom_3h::Cell;
use purifier_core::{FAVORITE_RPM, Mode, Settings};
use purifier_profiles::wire::{self, Product};

/// Persistent settings and model-specific switches, before interlocks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stored {
    /// Controller requests in its own numbering and brightness scale.
    pub settings: Settings,
    /// Smartmi UART gesture switch.
    pub gestures: bool,
    /// Elite plasma request.
    pub plasma: bool,
    /// Elite plasma request also in Sleep.
    pub plasma_in_sleep: bool,
    /// Elite UV request.
    pub uv: bool,
    /// 4 and 4 Pro negative-ion request.
    pub ionizer: bool,
    /// Favorite speed on boards that store RPM rather than an index.
    pub favorite_rpm: Option<u16>,
}

struct Slots {
    product: &'static Product,
    power: usize,
    mode: usize,
    favorite: usize,
    brightness: usize,
    buzzer: usize,
    lock: Option<usize>,
}

impl Slots {
    fn new(model: Model) -> Self {
        match model {
            Model::Mb3 => Self {
                product: &wire::MB3,
                power: Cell::RUN_STATE.index(),
                mode: Cell::MODE.index(),
                favorite: Cell::FAVORITE_SPEED.index(),
                brightness: Cell::LED_LEVEL.index(),
                buzzer: Cell::BEEP.index(),
                lock: Some(Cell::CHILD_LOCK.index()),
            },
            Model::Meb1 => Self {
                product: &wire::MEB1,
                power: 0,
                mode: 1,
                favorite: 2,
                brightness: 4,
                buzzer: 5,
                lock: Some(6),
            },
            Model::Mb5 | Model::Vb4 => Self {
                product: if model == Model::Mb5 {
                    &wire::MB5
                } else {
                    &wire::VB4
                },
                power: 5,
                mode: 0,
                favorite: 15,
                brightness: 34,
                buzzer: 1,
                lock: Some(7),
            },
            // Smartmi 0x60 is a one-shot handoff with 0x47. Leave both
            // untouched when changing ordinary child-lock state.
            Model::Za1 => Self {
                product: &wire::ZA1,
                power: 0x3f,
                mode: 0,
                favorite: 3,
                brightness: 0x1c,
                buzzer: 0x1d,
                lock: None,
            },
        }
    }
}

fn mode_code(mode: Mode) -> u8 {
    match mode {
        Mode::Auto => 0,
        Mode::Sleep => 1,
        Mode::Favorite => 2,
        Mode::Manual => 3,
    }
}

impl Stored {
    /// Controller settings before applying any board-specific extensions.
    #[must_use]
    pub const fn from_settings(settings: Settings) -> Self {
        Self {
            settings,
            gestures: false,
            plasma: false,
            plasma_in_sleep: false,
            uv: false,
            ionizer: false,
            favorite_rpm: None,
        }
    }

    /// Decode from an already verified image. Unknown values retain the caller's
    /// defaults. An incompatible image, or invalid resulting settings, gives None.
    #[must_use]
    pub fn decode(model: Model, image: &[u8], defaults: Self) -> Option<Self> {
        let layout = Layout::new(model);
        if !layout.matches(image) {
            return None;
        }
        let slots = Slots::new(model);
        let mut out = defaults;
        let settings = &mut out.settings;
        let read = |slot| layout.read(image, slot);
        let flag = |slot, default| match read(slot) {
            Some(0) => false,
            Some(1) => true,
            _ => default,
        };
        settings.power = flag(slots.power, settings.power);
        settings.buzzer = flag(slots.buzzer, settings.buzzer);
        if let Some(slot) = slots.lock {
            settings.child_lock = flag(slot, settings.child_lock);
        }
        if let Some(raw @ 0..=2) = read(slots.brightness) {
            settings.brightness = slots.product.wire.brightness(raw as u8);
        }
        let speeds = slots.product.speeds;
        let compound = matches!(model, Model::Mb3 | Model::Mb5 | Model::Vb4);
        let favorite = read(slots.favorite)?;
        if compound {
            if let Some(index) = speeds.favorite_index(favorite) {
                settings.favorite_level = index;
            }
            if let Some(rpm) = u16::try_from(favorite)
                .ok()
                .filter(|rpm| FAVORITE_RPM.contains(rpm))
            {
                out.favorite_rpm = Some(rpm);
            }
        } else if (favorite as usize) < speeds.favorite_rpm.len() {
            settings.favorite_level = favorite as u8;
        }
        let raw = read(slots.mode)?;
        let mode = if compound {
            match (model, raw) {
                (Model::Mb3, 2) => Some((3, 3)),
                (Model::Mb3, 3) => None,
                _ => decode_four_mode(raw),
            }
        } else {
            u8::try_from(raw).ok().map(|code| (code, 0))
        };
        if let Some((code, level)) = mode {
            settings.mode = match code {
                0 => Mode::Auto,
                1 => Mode::Sleep,
                2 => Mode::Favorite,
                3 if speeds.manual_rpm.is_some() => Mode::Manual,
                _ => settings.mode,
            };
            if level != 0 {
                settings.fan_level = level;
            }
        }
        match model {
            Model::Mb3 => {}
            Model::Meb1 => {
                if let Some(level @ 1..=3) = read(3) {
                    settings.fan_level = level as u8;
                }
                out.plasma = flag(9, out.plasma);
                out.plasma_in_sleep = !flag(10, !out.plasma_in_sleep);
                out.uv = flag(11, out.uv);
            }
            Model::Mb5 | Model::Vb4 => out.ionizer = flag(35, out.ionizer),
            Model::Za1 => out.gestures = flag(GESTURE_ENABLE, out.gestures),
        }
        speeds.accepts(*settings).then_some(out)
    }

    /// Apply only settings that changed relative to the last committed snapshot.
    /// Returns true if any bytes in the RAM image changed. The bus owner is
    /// responsible for flushing changed pages and confirming the write.
    pub fn update(&self, model: Model, image: &mut [u8], before: &Self) -> bool {
        let layout = Layout::new(model);
        if !layout.matches(image) {
            return false;
        }
        let mut changed = false;
        self.changes(model, before, |slot, value| {
            if layout.read(image, slot) != Some(value) {
                changed |= layout.write(image, slot, value);
            }
        });
        changed
    }

    /// Emit mapped changes without requiring a second copy of the EEPROM.
    pub fn changes(&self, model: Model, before: &Self, mut set: impl FnMut(usize, u32)) {
        let slots = Slots::new(model);
        let next = self.settings;
        let old = before.settings;
        if !slots.product.speeds.accepts(next) {
            return;
        }
        if next.power != old.power {
            set(slots.power, u32::from(next.power));
        }
        if next.buzzer != old.buzzer {
            set(slots.buzzer, u32::from(next.buzzer));
        }
        if next.child_lock != old.child_lock
            && let Some(slot) = slots.lock
        {
            set(slot, u32::from(next.child_lock));
        }
        if next.brightness != old.brightness {
            set(
                slots.brightness,
                u32::from(slots.product.wire.brightness(next.brightness)),
            );
        }
        let compound = matches!(model, Model::Mb3 | Model::Mb5 | Model::Vb4);
        if compound {
            if let Some(rpm) = self.favorite_rpm
                && self.favorite_rpm != before.favorite_rpm
            {
                set(slots.favorite, u32::from(rpm));
            }
        } else if next.favorite_level != old.favorite_level {
            set(slots.favorite, u32::from(next.favorite_level));
        }
        if next.mode != old.mode
            || (compound && next.mode == Mode::Manual && next.fan_level != old.fan_level)
        {
            let code = mode_code(next.mode);
            if compound {
                if let Some(value) = encode_four_mode(code, next.fan_level) {
                    set(
                        slots.mode,
                        if model == Model::Mb3 && value == 3 {
                            2
                        } else {
                            value
                        },
                    );
                }
            } else {
                set(slots.mode, u32::from(code));
            }
        }
        match model {
            Model::Mb3 => {}
            Model::Meb1 => {
                if next.fan_level != old.fan_level {
                    set(3, u32::from(next.fan_level));
                }
                if self.plasma != before.plasma {
                    set(9, u32::from(self.plasma));
                }
                if self.plasma_in_sleep != before.plasma_in_sleep {
                    set(10, u32::from(!self.plasma_in_sleep));
                }
                if self.uv != before.uv {
                    set(11, u32::from(self.uv));
                }
            }
            Model::Mb5 | Model::Vb4 => {
                if self.ionizer != before.ionizer {
                    set(35, u32::from(self.ionizer));
                }
            }
            Model::Za1 => {
                if self.gestures != before.gestures {
                    set(GESTURE_ENABLE, u32::from(self.gestures));
                }
            }
        }
    }
}
