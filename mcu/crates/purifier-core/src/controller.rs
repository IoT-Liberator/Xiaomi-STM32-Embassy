//! Keeps the requested settings and turns them, with the air readings, into the speed the fan
//! should have. The control loop of each application owns one; the host link and the panel change
//! it through requests. The motor supervisor has the last word on the speed.
use crate::curve::CurveParams;
use crate::hz_speed_table::{STOCK_AUTO_INTERVAL_MS, SpeedTable};
use crate::profile::{AirSample, AutoState, Rpm, SpeedProfile, UnitSpeeds};
use crate::settings::{
    BRIGHTNESS_MAX, FAN_LEVEL_MAX, FAN_LEVEL_MIN, FAVORITE_LEVEL_MAX, FAVORITE_RPM, Mode, Reject,
    Request, Settings,
};

mod curve_commands;
pub use curve_commands::{CurveReject, CurveSlot};

/// Cause of the last effective mode change, as reported in `91:30`.
pub const CAUSE_INTENT: u8 = 0;
/// A mode change by a context switch (`91:32` without start).
pub const CAUSE_CONTEXT: u8 = 1;

// The 3H works in whole Hz of its fan clock, the four other models in RPM.
#[derive(Clone, Copy)]
enum Speeds {
    Clock(Option<SpeedTable>),
    Nominal(&'static SpeedProfile, UnitSpeeds),
}

/// Owns requested settings and a validated speed table.
pub struct Controller {
    settings: Settings,
    speeds: Speeds,
    auto_band: AutoState,
    mode_gen: u16,
    last_mode_cause: u8,
    /// Power was off at some point since the flag was last taken.
    power_dip: bool,
    auto: CurveSlot,
    sleep: CurveSlot,
    /// Favorite clock that replaces the level's entry, for a favorite speed that is not one of
    /// the levels (stock MIIO 10:7).
    favorite_hz: Option<u16>,
    /// Favorite speed that no level has, on products with nominal speeds.
    favorite_rpm: Option<Rpm>,
}
impl Controller {
    /// Clamp initial settings to device ranges.
    #[must_use]
    pub const fn new(mut initial: Settings, table: Option<SpeedTable>) -> Self {
        if initial.fan_level < FAN_LEVEL_MIN {
            initial.fan_level = FAN_LEVEL_MIN;
        }
        if initial.fan_level > FAN_LEVEL_MAX {
            initial.fan_level = FAN_LEVEL_MAX;
        }
        if initial.favorite_level > FAVORITE_LEVEL_MAX {
            initial.favorite_level = FAVORITE_LEVEL_MAX;
        }
        if initial.brightness > BRIGHTNESS_MAX {
            initial.brightness = BRIGHTNESS_MAX;
        }
        Self {
            settings: initial,
            speeds: Speeds::Clock(table),
            auto_band: AutoState::new(),
            mode_gen: 0,
            last_mode_cause: CAUSE_INTENT,
            power_dip: !initial.power,
            auto: CurveSlot {
                rev: 0,
                params: CurveParams::AUTO_DEFAULT,
            },
            sleep: CurveSlot {
                rev: 0,
                params: CurveParams::SLEEP_DEFAULT,
            },
            favorite_hz: None,
            favorite_rpm: None,
        }
    }
    /// Restore settings for a product without coercing unsupported levels or modes.
    #[must_use]
    pub fn for_profile(initial: Settings, profile: &'static SpeedProfile) -> Option<Self> {
        if !profile.accepts(initial) {
            return None;
        }
        let mut controller = Self::new(initial, None);
        controller.speeds = Speeds::Nominal(profile, profile.speeds()?);
        Some(controller)
    }

    /// The speeds of the model, or None on the 3H, which works in whole Hz.
    #[must_use]
    pub const fn profile(&self) -> Option<&'static SpeedProfile> {
        match self.speeds {
            Speeds::Nominal(p, _) => Some(p),
            Speeds::Clock(_) => None,
        }
    }

    /// Whether this controller supports the three-level Manual mode.
    #[must_use]
    pub fn has_manual(&self) -> bool {
        self.profile()
            .is_none_or(|profile| profile.manual_rpm.is_some())
    }

    /// Nominal demand before safety and quantization. None on the 3H, which works in whole
    /// Hz. Missing air samples use the sleep target.
    #[must_use]
    pub fn demand_rpm(&mut self, now_ms: u64, sample: AirSample) -> Option<Rpm> {
        let Speeds::Nominal(profile, table) = &self.speeds else {
            return None;
        };
        if !self.settings.power {
            return None;
        }
        let band = if self.settings.mode == Mode::Auto {
            self.auto_band.step(profile, now_ms, sample)
        } else {
            None
        };
        match self.favorite_rpm {
            Some(rpm) if self.settings.mode == Mode::Favorite => Some(rpm),
            _ => table.demand(self.settings, band),
        }
    }

    /// Favorite speed, and whether a level has it. None on the 3H, which works in whole Hz.
    #[must_use]
    pub fn favorite_rpm(&self) -> Option<(u16, bool)> {
        let Speeds::Nominal(_, table) = &self.speeds else {
            return None;
        };
        match self.favorite_rpm {
            Some(rpm) => Some((rpm.get(), false)),
            None => table
                .favorites()
                .get(usize::from(self.settings.favorite_level))
                .map(|&rpm| (rpm, true)),
        }
    }

    /// Replace the speed table of the 3H, whose speeds are in its EEPROM or changed at run
    /// time. `None` stops the fan, as at start without a table.
    pub fn set_table(&mut self, table: Option<SpeedTable>) {
        if let Speeds::Clock(current) = &mut self.speeds
            && *current != table
        {
            *current = table;
            self.auto_band = AutoState::new();
        }
    }
    /// Run Favorite at `hz` instead of the level's entry; `None` goes back to the entry. The
    /// caller keeps it inside the motor range, as [`SpeedTable::new`] does for the table.
    pub fn set_favorite_hz(&mut self, hz: Option<u16>) {
        self.favorite_hz = hz.filter(|hz| *hz > 0);
    }
    /// Apply an absolute, idempotent request.
    ///
    /// # Errors
    /// Returns `OutOfRange` for invalid levels or brightness.
    pub fn apply(&mut self, r: Request) -> Result<bool, Reject> {
        let mut next = self.settings;
        let mut favorite = self.favorite_rpm;
        match r {
            Request::SetPower(v) => next.power = v,
            Request::SetMode(v) if v != Mode::Manual || self.has_manual() => next.mode = v,
            Request::SetFanLevel(v)
                if self.has_manual() && (FAN_LEVEL_MIN..=FAN_LEVEL_MAX).contains(&v) =>
            {
                next.fan_level = v;
            }
            Request::SetFavoriteLevel(v)
                if self.profile().map_or(v <= FAVORITE_LEVEL_MAX, |p| {
                    usize::from(v) < p.favorite_rpm.len()
                }) =>
            {
                next.favorite_level = v;
                favorite = None;
            }
            Request::SetFavoriteRpm(v) if FAVORITE_RPM.contains(&v) => {
                let Speeds::Nominal(_, table) = &self.speeds else {
                    return Err(Reject::OutOfRange);
                };
                let level = table.favorites().iter().position(|&rpm| rpm == v);
                if let Some(level) = level.and_then(|i| u8::try_from(i).ok()) {
                    next.favorite_level = level;
                    favorite = None;
                } else {
                    favorite = Rpm::new(v);
                }
            }
            Request::SetChildLock(v) => next.child_lock = v,
            Request::SetBuzzer(v) => next.buzzer = v,
            Request::SetBrightness(v) if v <= BRIGHTNESS_MAX => next.brightness = v,
            _ => return Err(Reject::OutOfRange),
        }
        if matches!(r, Request::SetPower(_) | Request::SetMode(_)) {
            // Every accepted power or mode intent, also one that changes nothing.
            self.mode_gen = self.mode_gen.wrapping_add(1);
        }
        let speed = favorite != self.favorite_rpm;
        self.favorite_rpm = favorite;
        Ok(self.commit(next, CAUSE_INTENT) || speed)
    }
    fn commit(&mut self, next: Settings, cause: u8) -> bool {
        if next.power != self.settings.power || next.mode != self.settings.mode {
            self.auto_band = AutoState::new();
        }
        if next.mode != self.settings.mode {
            self.last_mode_cause = cause;
        }
        if !next.power {
            self.power_dip = true;
        }
        let changed = next != self.settings;
        self.settings = next;
        changed
    }
    /// Generation of the mode intent: grows, wrapping, with every accepted power or mode intent.
    #[must_use]
    pub const fn mode_gen(&self) -> u16 {
        self.mode_gen
    }
    /// [`CAUSE_CONTEXT`] when the last effective mode change came from a context switch, else
    /// [`CAUSE_INTENT`].
    #[must_use]
    pub const fn last_mode_cause(&self) -> u8 {
        self.last_mode_cause
    }
    /// Whether power is off, or was off at some point since the previous call.
    pub fn take_power_dip(&mut self) -> bool {
        let dip = self.power_dip || !self.settings.power;
        self.power_dip = false;
        dip
    }
    /// Current settings.
    #[must_use]
    pub const fn settings(&self) -> Settings {
        self.settings
    }
    /// Compute requested Hz; unknown tables fail closed.
    #[must_use]
    pub fn demand_hz(&mut self, now_ms: u64, pm25: Option<u16>) -> u16 {
        let Speeds::Clock(Some(SpeedTable(t))) = self.speeds else {
            return 0;
        };
        if !self.settings.power {
            return 0;
        }
        match self.settings.mode {
            Mode::Sleep => t.sleep_hz,
            Mode::Manual => match self.settings.fan_level {
                1 => t.manual_hz.first().copied().unwrap_or(0),
                2 => t.manual_hz.get(1).copied().unwrap_or(0),
                _ => t.manual_hz.get(2).copied().unwrap_or(0),
            },
            Mode::Favorite => self.favorite_hz.unwrap_or_else(|| {
                t.favorite_hz
                    .get(usize::from(self.settings.favorite_level))
                    .copied()
                    .unwrap_or(0)
            }),
            Mode::Auto => match pm25 {
                None => {
                    self.auto_band = AutoState::new();
                    t.auto_no_reading_hz
                }
                Some(pm) => {
                    let (band, near) = t.stock_band(pm);
                    let step = self
                        .auto_band
                        .follow(now_ms, band, near, STOCK_AUTO_INTERVAL_MS, 0);
                    t.stock_auto_hz(step)
                }
            },
        }
    }
}
