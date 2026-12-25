//! Pure settings and demand calculation. The board supplies the speed values.

use crate::MotorParams;
use crate::curve::{self, ANCHORS, CurveParams, CurveSet};
use crate::profile::{AirSample, AutoState, Rpm, SpeedProfile, UnitSpeeds};

/// Operating mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Automatic mode follows PM2.5.
    Auto,
    /// Sleep mode uses its fixed speed.
    Sleep,
    /// Favorite mode uses the frequency of the favorite level.
    Favorite,
    /// Manual mode uses the fan level.
    Manual,
}
/// Requested settings, independent of safety interlocks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    /// Requested power state.
    pub power: bool,
    /// Requested operating mode.
    pub mode: Mode,
    /// Requested manual fan level.
    pub fan_level: u8,
    /// Requested favorite level.
    pub favorite_level: u8,
    /// Requested child lock state.
    pub child_lock: bool,
    /// Requested buzzer state.
    pub buzzer: bool,
    /// Requested display brightness.
    pub brightness: u8,
}
/// An absolute settings request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request {
    /// Set power.
    SetPower(bool),
    /// Set the operating mode.
    SetMode(Mode),
    /// Set the manual fan level.
    SetFanLevel(u8),
    /// Set the favorite level.
    SetFavoriteLevel(u8),
    /// Set the favorite speed in RPM, on products with nominal speeds.
    SetFavoriteRpm(u16),
    /// Set the child lock.
    SetChildLock(bool),
    /// Set the buzzer.
    SetBuzzer(bool),
    /// Set display brightness.
    SetBrightness(u8),
}
/// Rejected settings request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reject {
    /// A requested value is outside the device range.
    OutOfRange,
}
/// Minimum manual fan level.
pub const FAN_LEVEL_MIN: u8 = 1;
/// Maximum manual fan level.
pub const FAN_LEVEL_MAX: u8 = 3;
/// Maximum favorite level.
pub const FAVORITE_LEVEL_MAX: u8 = 14;
/// Favorite speeds a request may name. The motor's supervisor narrows them to its own range.
pub const FAVORITE_RPM: core::ops::RangeInclusive<u16> = 200..=2300;
/// Number of automatic steps (the stock PM2.5 bands).
pub const AUTO_STEPS: usize = 6;
/// Number of favorite levels (zero through `FAVORITE_LEVEL_MAX`).
pub const FAVORITE_LEVELS: usize = FAVORITE_LEVEL_MAX as usize + 1;
/// Maximum display brightness.
pub const BRIGHTNESS_MAX: u8 = 2;
/// Inclusive PM2.5 threshold and requested frequency.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AutoStep {
    /// Inclusive PM2.5 threshold in µg/m³.
    pub pm25_at_least: u16,
    /// Requested clock frequency in Hz.
    pub hz: u16,
}
/// Unvalidated speed values, as the board supplies them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpeedTableRaw {
    /// Manual frequencies for levels one through three.
    pub manual_hz: [u16; 3],
    /// Sleep frequency.
    pub sleep_hz: u16,
    /// Frequency for each favorite level, zero through `FAVORITE_LEVEL_MAX`, non-decreasing.
    pub favorite_hz: [u16; FAVORITE_LEVELS],
    /// Automatic thresholds and frequencies.
    pub auto_steps: [AutoStep; AUTO_STEPS],
    /// Automatic falling threshold hysteresis in µg/m³.
    pub auto_hysteresis: u16,
    /// With it Auto follows the air as the original 3H does, and this is its speed for 21
    /// to 35 µg/m³, between the first two of `auto_steps`.
    pub auto_low_hz: Option<u16>,
    /// Automatic frequency when PM2.5 is unavailable.
    pub auto_no_reading_hz: u16,
}
/// The 3H looks at the air in this interval while its speed fits.
const STOCK_AUTO_INTERVAL_MS: u64 = 10_000;
/// PM2.5 above which the 3H leaves its lowest speed, and down to which it does not
/// come back to it.
const STOCK_CLEAN: u16 = 20;
const STOCK_CLEAN_AGAIN: u16 = 10;
/// Distance from a limit within which a change ends one step early.
const STOCK_MARGIN: u16 = 7;

impl SpeedTableRaw {
    /// Step of the 3H for a reading, 0 to 6, and whether it is near a limit. Step 1 is
    /// `auto_low_hz`, each later one has its place in `auto_steps`.
    fn stock_band(&self, pm: u16) -> (usize, bool) {
        if pm <= STOCK_CLEAN {
            return (0, pm > STOCK_CLEAN_AGAIN);
        }
        let limits = self
            .auto_steps
            .iter()
            .skip(1)
            .map(|next| next.pm25_at_least.saturating_sub(1));
        let above = limits.clone().filter(|limit| *limit < pm).count();
        let band = above.saturating_add(1);
        let near = limits.into_iter().any(|l| l.abs_diff(pm) <= STOCK_MARGIN);
        // The low step has no such margin.
        (band, near && band > 1)
    }

    fn stock_auto_hz(&self, step: usize) -> u16 {
        let speed = |i: usize| self.auto_steps.get(i).map(|step| step.hz);
        let (Some(first), Some(second)) = (speed(0), speed(1)) else {
            return 0;
        };
        match step {
            0 => first,
            // The other speeds are the unit's. This one stays between them.
            1 => self.auto_low_hz.unwrap_or(first).clamp(first, second),
            _ => speed(step.saturating_sub(1)).unwrap_or(0),
        }
    }
}

/// Validated speed values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpeedTable(SpeedTableRaw);
impl SpeedTable {
    /// Validate monotonicity and require every frequency to fit the validated motor range.
    #[must_use]
    pub fn new(raw: SpeedTableRaw, motor: MotorParams) -> Option<Self> {
        let range = motor.min_run_hz()..=motor.max_hz();
        let in_range = raw
            .manual_hz
            .into_iter()
            .chain(raw.favorite_hz)
            .chain([raw.sleep_hz, raw.auto_no_reading_hz])
            .chain(raw.auto_low_hz)
            .chain(raw.auto_steps.into_iter().map(|step| step.hz))
            .all(|hz| range.contains(&hz));
        let [low, medium, high] = raw.manual_hz;
        let [first, ..] = raw.auto_steps;
        if !in_range
            || low == 0
            || low > medium
            || medium > high
            || raw.sleep_hz == 0
            || raw.favorite_hz.contains(&0)
            || raw
                .favorite_hz
                .windows(2)
                .any(|w| w.first().zip(w.get(1)).is_none_or(|(a, b)| a > b))
            || raw.auto_no_reading_hz == 0
            || first.hz == 0
            || first.pm25_at_least != 0
            || raw.auto_steps.windows(2).any(|w| {
                w.first()
                    .zip(w.get(1))
                    .is_none_or(|(a, b)| a.pm25_at_least >= b.pm25_at_least || a.hz > b.hz)
            })
            || raw.auto_steps.windows(2).any(|w| {
                w.get(1).zip(w.first()).is_none_or(|(b, a)| {
                    b.pm25_at_least.saturating_sub(a.pm25_at_least) <= raw.auto_hysteresis
                })
            })
        {
            None
        } else {
            Some(Self(raw))
        }
    }
}
/// One curve parameter set with the host revision that set it; revision 0 is the boot default.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CurveSlot {
    /// Host revision; 0 = MCU default.
    pub rev: u16,
    /// Parameters.
    pub params: CurveParams,
}

/// Why a curve command was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CurveReject {
    /// A value is out of range, or the request is malformed.
    OutOfRange,
    /// The curve is not active on this board.
    Unsupported,
    /// The state the request was conditional on has changed.
    Stale,
}

/// Cause of the last effective mode change, as reported in `CurveState`.
pub const CAUSE_INTENT: u8 = 0;
/// A mode change by a context switch (`SetModeIf` without start).
pub const CAUSE_CONTEXT: u8 = 1;

// Existing 3H applications and curves use whole Hz. New products keep RPM
// through the control step, with only one active table per controller.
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
    auto_step: Option<usize>,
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
            auto_step: None,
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

    /// The product attached to this controller, or None for the legacy 3H Hz path.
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

    /// Apply a complete unit calibration. On rejection the current table and
    /// classification remain unchanged.
    #[must_use]
    pub fn set_unit_speeds(&mut self, table: UnitSpeeds) -> bool {
        let Some(profile) = self.profile() else {
            return false;
        };
        if !table.valid_for(profile) {
            return false;
        }
        self.speeds = Speeds::Nominal(profile, table);
        self.auto_band = AutoState::new();
        true
    }

    /// Nominal demand before safety and quantization. No RPM is reconstructed
    /// from a legacy Hz request. Missing air samples use the sleep target.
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

    /// Favorite speed, and whether a level has it. None on the legacy 3H Hz path.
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

    /// Replace the legacy speed table, for speeds stored per unit (the stock EEPROM) or changed at run
    /// time. `None` stops the fan, as at start without a table.
    pub fn set_table(&mut self, table: Option<SpeedTable>) {
        if let Speeds::Clock(current) = &mut self.speeds
            && *current != table
        {
            *current = table;
            self.auto_step = None;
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
            self.auto_step = None;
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
    /// Whether the board has a curve: the host may write its parameters.
    #[must_use]
    pub fn curve_ready(&self) -> bool {
        self.anchor_y().is_some()
    }
    /// Whether the curve runs in place of the Auto steps and the fixed Sleep speed: from the
    /// first parameters the host wrote since the start.
    #[must_use]
    pub fn curve_active(&self) -> bool {
        self.curve_ready() && (self.auto.rev != 0 || self.sleep.rev != 0)
    }
    /// PM2.5 of the curve anchors: 0 and the limits between the Auto bands.
    #[must_use]
    pub fn anchor_x(&self) -> [u16; ANCHORS] {
        let limit = |i: usize| match &self.speeds {
            Speeds::Clock(Some(SpeedTable(table))) => table
                .auto_steps
                .get(i)
                .map(|step| step.pm25_at_least.saturating_sub(1)),
            Speeds::Clock(None) => curve::STOCK_X.get(i).copied(),
            Speeds::Nominal(profile, _) => match i.checked_sub(1) {
                Some(band) => profile.pm25_limits.get(band).copied(),
                None => Some(0),
            },
        };
        core::array::from_fn(|i| limit(i).unwrap_or(0))
    }
    /// Speeds of the curve anchors: the Auto speeds, in the unit of the table.
    #[must_use]
    pub fn anchor_y(&self) -> Option<[u16; ANCHORS]> {
        match &self.speeds {
            Speeds::Clock(table) => table.map(|SpeedTable(t)| t.auto_steps.map(|step| step.hz)),
            Speeds::Nominal(_, table) => Some(table.auto_rpm),
        }
    }
    /// Auto speed for the band of the coarse particles, 0 without them.
    #[must_use]
    pub fn coarse_floor(&self, sample: AirSample) -> u16 {
        let Speeds::Nominal(profile, table) = &self.speeds else {
            return 0;
        };
        let coarse = AirSample {
            pm25: None,
            ..sample
        };
        profile
            .band(coarse)
            .and_then(|band| table.auto_rpm.get(band))
            .copied()
            .unwrap_or(0)
    }
    /// Speed of Auto without a PM2.5 reading, from the speed table.
    #[must_use]
    pub fn auto_no_reading(&self) -> Option<u16> {
        match self.speeds {
            Speeds::Clock(table) => table.map(|SpeedTable(t)| t.auto_no_reading_hz),
            Speeds::Nominal(_, table) => Some(table.sleep_rpm),
        }
    }
    /// One curve set.
    #[must_use]
    pub const fn curve(&self, set: CurveSet) -> CurveSlot {
        match set {
            CurveSet::Auto => self.auto,
            CurveSet::Sleep => self.sleep,
        }
    }
    /// The set of the current mode, or `None` in manual and favorite.
    #[must_use]
    pub const fn current_set(&self) -> Option<CurveSet> {
        match self.settings.mode {
            Mode::Auto => Some(CurveSet::Auto),
            Mode::Sleep => Some(CurveSet::Sleep),
            Mode::Manual | Mode::Favorite => None,
        }
    }
    /// `SetCurve` (§4.2): replace one set atomically.
    ///
    /// # Errors
    /// `OutOfRange` for revision 0, a value out of range or anchors that no longer increase;
    /// then `Unsupported` while the curve is inactive.
    pub fn set_curve(
        &mut self,
        set: CurveSet,
        rev: u16,
        params: CurveParams,
    ) -> Result<(), CurveReject> {
        if rev == 0 || params.shifted(self.anchor_x()).is_none() {
            return Err(CurveReject::OutOfRange);
        }
        if !self.curve_ready() {
            return Err(CurveReject::Unsupported);
        }
        let slot = CurveSlot { rev, params };
        match set {
            CurveSet::Auto => self.auto = slot,
            CurveSet::Sleep => self.sleep = slot,
        }
        Ok(())
    }
    /// `SetModeIf` (§4.2): a context switch (`start = false`) or a start from off
    /// (`start = true`), conditional on the mode generation and the revision of the set.
    ///
    /// # Errors
    /// In order: `OutOfRange` for a pair other than (Auto, Auto) or (Sleep, Sleep) or revision 0;
    /// `Unsupported` while the curve is inactive; `Stale` when the generation or the revision
    /// differ, or for a switch the power is off or the mode is neither Auto nor Sleep, or for a
    /// start the power is on.
    pub fn set_mode_if(
        &mut self,
        mode: Mode,
        expect_gen: u16,
        require_set: CurveSet,
        require_rev: u16,
        start: bool,
    ) -> Result<bool, CurveReject> {
        let pair = matches!(
            (mode, require_set),
            (Mode::Auto, CurveSet::Auto) | (Mode::Sleep, CurveSet::Sleep)
        );
        if !pair || require_rev == 0 {
            return Err(CurveReject::OutOfRange);
        }
        if !self.curve_ready() {
            return Err(CurveReject::Unsupported);
        }
        let stale = self.mode_gen != expect_gen
            || self.curve(require_set).rev != require_rev
            || if start {
                self.settings.power
            } else {
                !self.settings.power || self.current_set().is_none()
            };
        if stale {
            return Err(CurveReject::Stale);
        }
        let mut next = self.settings;
        next.mode = mode;
        if start {
            next.power = true;
            self.mode_gen = self.mode_gen.wrapping_add(1);
            Ok(self.commit(next, CAUSE_INTENT))
        } else {
            Ok(self.commit(next, CAUSE_CONTEXT))
        }
    }
    /// `SetIfGen` (§4.2): power and/or mode, conditional on the mode generation, for any mode.
    /// Power is applied first, then the mode; the generation grows by exactly one.
    ///
    /// # Errors
    /// `OutOfRange` when both are `None`, `Unsupported` for absent Manual mode,
    /// or `Stale` when the generation differs.
    pub fn set_if_gen(
        &mut self,
        expect_gen: u16,
        power: Option<bool>,
        mode: Option<Mode>,
    ) -> Result<bool, CurveReject> {
        if power.is_none() && mode.is_none() {
            return Err(CurveReject::OutOfRange);
        }
        if mode == Some(Mode::Manual) && !self.has_manual() {
            return Err(CurveReject::Unsupported);
        }
        if self.mode_gen != expect_gen {
            return Err(CurveReject::Stale);
        }
        let mut next = self.settings;
        if let Some(power) = power {
            next.power = power;
        }
        if let Some(mode) = mode {
            next.mode = mode;
        }
        self.mode_gen = self.mode_gen.wrapping_add(1);
        Ok(self.commit(next, CAUSE_INTENT))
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
            self.auto_step = None;
            return 0;
        };
        if !self.settings.power {
            self.auto_step = None;
            return 0;
        }
        if self.settings.mode != Mode::Auto {
            self.auto_step = None;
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
                    self.auto_step = None;
                    self.auto_band = AutoState::new();
                    t.auto_no_reading_hz
                }
                Some(pm) if t.auto_low_hz.is_some() => {
                    let (band, near) = t.stock_band(pm);
                    let step = self
                        .auto_band
                        .follow(now_ms, band, near, STOCK_AUTO_INTERVAL_MS, 0);
                    t.stock_auto_hz(step)
                }
                Some(pm) => {
                    let plain = t
                        .auto_steps
                        .iter()
                        .rposition(|s| s.pm25_at_least <= pm)
                        .unwrap_or(0);
                    let step = match self.auto_step {
                        Some(cur) if plain < cur => t
                            .auto_steps
                            .iter()
                            .enumerate()
                            .rfind(|(i, s)| {
                                *i <= cur && s.pm25_at_least.saturating_sub(t.auto_hysteresis) <= pm
                            })
                            .map_or(0, |(i, _)| i),
                        _ => plain,
                    };
                    self.auto_step = Some(step);
                    t.auto_steps
                        .get(step)
                        .map_or(t.auto_no_reading_hz, |s| s.hz)
                }
            },
        }
    }
}
