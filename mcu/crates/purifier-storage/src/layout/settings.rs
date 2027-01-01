//! Decode each setting independently and write only the fields that change.
//! An unknown value leaves its neighbours intact and stays in the image.
use super::{GESTURE_ENABLE, Layout, decode_four_mode, encode_four_mode, mb5_vb4, meb1};
use purifier_core::{FAVORITE_RPM, Mode, Settings};
use purifier_profiles::wire::product;
use purifier_profiles::{BufferedModel, SettingsMap};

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

/// The owner of a stored Favorite. A raw word must survive even when its
/// value lies outside the active motor's permitted range.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Favorite {
    /// Preset index.
    Level,
    /// Controller setting in nominal RPM.
    Rpm,
    /// Unmodified user-editable calibration word shared with the host.
    RawRpm,
}

/// Settings outside the controller's per-field startup merge.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Auxiliary {
    /// All interactive preferences belong to the controller.
    None,
    /// Separate manual level, plasma, sleep override and UV.
    PlasmaAndUv,
    /// Ionizer enable.
    Ionizer,
    /// Gesture recognition.
    Gestures,
}

impl Layout {
    // All image layouts store three levels. Conversion is symmetric and the
    // EEPROM polarity belongs to the field, independently of UART numbering.
    const BRIGHTNESS_MAX: u8 = purifier_core::BRIGHTNESS_MAX;

    const fn brightness(self, level: u8) -> u8 {
        match self.map {
            SettingsMap::FullRecords | SettingsMap::GasRecords => {
                Self::BRIGHTNESS_MAX.saturating_sub(level)
            }
            SettingsMap::CompactRecords | SettingsMap::FourRecords => level,
        }
    }

    /// Storage representation, independent of Manual mode encoding.
    #[must_use]
    pub const fn favorite(self) -> Favorite {
        match self.map {
            SettingsMap::FullRecords => Favorite::RawRpm,
            SettingsMap::FourRecords => Favorite::Rpm,
            SettingsMap::GasRecords | SettingsMap::CompactRecords => Favorite::Level,
        }
    }

    /// Auxiliary controls restored before accepting commands for them.
    #[must_use]
    pub const fn auxiliary(self) -> Auxiliary {
        match self.map {
            SettingsMap::FullRecords => Auxiliary::None,
            SettingsMap::CompactRecords => Auxiliary::PlasmaAndUv,
            SettingsMap::FourRecords => Auxiliary::Ionizer,
            SettingsMap::GasRecords => Auxiliary::Gestures,
        }
    }
}

/// A single mode word also encodes the manual level.
fn compound_mode(layout: Layout) -> bool {
    matches!(
        layout.map,
        SettingsMap::FullRecords | SettingsMap::FourRecords
    )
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
    pub fn decode(model: BufferedModel, image: &[u8], defaults: Self) -> Option<Self> {
        let layout = Layout::for_model(model.model())?;
        if !layout.matches(image) {
            return None;
        }
        let slots = layout.slots();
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
        if let Some(value) =
            read(slots.brightness).filter(|level| *level <= u32::from(Layout::BRIGHTNESS_MAX))
        {
            settings.brightness = layout.brightness(value as u8);
        }
        let speeds = product(model).speeds;
        let compound = compound_mode(layout);
        let favorite = read(slots.favorite)?;
        if layout.favorite() != Favorite::Level {
            if let Some(index) = speeds.favorite_index(favorite) {
                settings.favorite_level = index;
            }
            if let Some(rpm) = u16::try_from(favorite)
                .ok()
                .filter(|rpm| FAVORITE_RPM.contains(rpm))
            {
                out.favorite_rpm = Some(rpm);
            }
        } else {
            // An index owns the whole choice. A nominal RPM sampled from
            // the controller before decoding must not override this level.
            out.favorite_rpm = None;
            if (favorite as usize) < speeds.favorite_rpm.len() {
                settings.favorite_level = favorite as u8;
            }
        }
        let raw = read(slots.mode)?;
        let mode = if compound {
            match (layout.map, raw) {
                (SettingsMap::FullRecords, 2) => Some((3, 3)),
                (SettingsMap::FullRecords, 3) => None,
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
        match layout.auxiliary() {
            Auxiliary::None => {}
            Auxiliary::PlasmaAndUv => {
                if let Some(level @ 1..=3) = read(meb1::MANUAL_LEVEL) {
                    settings.fan_level = level as u8;
                }
                out.plasma = flag(meb1::PLASMA, out.plasma);
                out.plasma_in_sleep = !flag(meb1::NO_PLASMA_IN_SLEEP, !out.plasma_in_sleep);
                out.uv = flag(meb1::UV, out.uv);
            }
            Auxiliary::Ionizer => out.ionizer = flag(mb5_vb4::IONIZER, out.ionizer),
            Auxiliary::Gestures => out.gestures = flag(GESTURE_ENABLE, out.gestures),
        }
        Self::accepts(model, *settings).then_some(out)
    }

    fn accepts(model: BufferedModel, settings: Settings) -> bool {
        settings.brightness <= Layout::BRIGHTNESS_MAX && product(model).speeds.accepts(settings)
    }

    fn favorite_value(&self, layout: Layout) -> Option<u32> {
        if layout.favorite() != Favorite::Level {
            self.favorite_rpm.map(u32::from)
        } else {
            Some(u32::from(self.settings.favorite_level))
        }
    }

    /// A valid explicit choice for a previously erased Favorite. The v17
    /// settings adapter owns its persisted nominal RPM separately.
    #[must_use]
    pub fn favorite_slot(&self, model: BufferedModel) -> Option<(usize, u32)> {
        let layout = Layout::for_model(model.model())?;
        if !Self::accepts(model, self.settings) {
            return None;
        }
        Some((layout.slots().favorite, self.favorite_value(layout)?))
    }

    /// An explicit SET equal to the control fallback is still the first choice
    /// when the EEPROM slot was erased. Leave all other slots untouched.
    pub fn initialize_favorite(&self, model: BufferedModel, image: &mut [u8]) -> bool {
        let Some(layout) = Layout::for_model(model.model()) else {
            return false;
        };
        layout.favorite_erased(image)
            && self
                .favorite_slot(model)
                .is_some_and(|(slot, value)| layout.write(image, slot, value))
    }

    /// Apply only settings that changed relative to the last committed snapshot.
    /// Returns true if any bytes in the RAM image changed. The bus owner is
    /// responsible for flushing changed pages and confirming the write.
    pub fn update(&self, model: BufferedModel, image: &mut [u8], before: &Self) -> bool {
        let Some(layout) = Layout::for_model(model.model()) else {
            return false;
        };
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
    pub fn changes(&self, model: BufferedModel, before: &Self, mut set: impl FnMut(usize, u32)) {
        let Some(layout) = Layout::for_model(model.model()) else {
            return;
        };
        let slots = layout.slots();
        let next = self.settings;
        let old = before.settings;
        if !Self::accepts(model, next) {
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
                u32::from(layout.brightness(next.brightness)),
            );
        }
        let compound = compound_mode(layout);
        if let Some(value) = self.favorite_value(layout)
            && Some(value) != before.favorite_value(layout)
        {
            set(slots.favorite, value);
        }
        if next.mode != old.mode
            || (compound && next.mode == Mode::Manual && next.fan_level != old.fan_level)
        {
            let code = mode_code(next.mode);
            if compound {
                if let Some(value) = encode_four_mode(code, next.fan_level) {
                    set(
                        slots.mode,
                        if layout.map == SettingsMap::FullRecords && value == 3 {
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
        match layout.auxiliary() {
            Auxiliary::None => {}
            Auxiliary::PlasmaAndUv => {
                if next.fan_level != old.fan_level {
                    set(meb1::MANUAL_LEVEL, u32::from(next.fan_level));
                }
                if self.plasma != before.plasma {
                    set(meb1::PLASMA, u32::from(self.plasma));
                }
                if self.plasma_in_sleep != before.plasma_in_sleep {
                    set(meb1::NO_PLASMA_IN_SLEEP, u32::from(!self.plasma_in_sleep));
                }
                if self.uv != before.uv {
                    set(meb1::UV, u32::from(self.uv));
                }
            }
            Auxiliary::Ionizer => {
                if self.ionizer != before.ionizer {
                    set(mb5_vb4::IONIZER, u32::from(self.ionizer));
                }
            }
            Auxiliary::Gestures => {
                if self.gestures != before.gestures {
                    set(GESTURE_ENABLE, u32::from(self.gestures));
                }
            }
        }
    }
}
