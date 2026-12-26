//! The speeds of the 3H in whole Hz of its fan clock, and the PM2.5 steps of its Auto. The board
//! crate and the settings memory supply the values, [`crate::Controller`] reads them.
use crate::MotorParams;
use crate::profile::Rpm;
use crate::settings::FAVORITE_LEVEL_MAX;

/// Number of automatic steps (the stock PM2.5 bands).
pub const AUTO_STEPS: usize = 6;
/// Number of favorite levels (zero through `FAVORITE_LEVEL_MAX`).
pub const FAVORITE_LEVELS: usize = FAVORITE_LEVEL_MAX as usize + 1;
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
    /// Automatic frequency for 21 to 35 µg/m³, between the first two of `auto_steps`.
    pub auto_low_hz: u16,
    /// Automatic frequency when PM2.5 is unavailable.
    pub auto_no_reading_hz: u16,
}
/// The 3H looks at the air in this interval while its speed fits.
pub(super) const STOCK_AUTO_INTERVAL_MS: u64 = 10_000;
/// PM2.5 above which the 3H leaves its lowest speed, and down to which it does not
/// come back to it.
const STOCK_CLEAN: u16 = 20;
const STOCK_CLEAN_AGAIN: u16 = 10;
/// Distance from a limit within which a change ends one step early.
const STOCK_MARGIN: u16 = 7;

/// Additional automatic step and calibrated thresholds from the 3H.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Calibration {
    pub limits: [u16; 5],
    pub low_rpm: u16,
    pub fallback_rpm: u16,
}

impl From<SpeedTableRaw> for Calibration {
    fn from(raw: SpeedTableRaw) -> Self {
        let [_, b1, b2, b3, b4, b5] = raw.auto_steps;
        Self {
            limits: [b1, b2, b3, b4, b5].map(|s| s.pm25_at_least.saturating_sub(1)),
            low_rpm: raw.auto_low_hz.saturating_mul(Rpm::RPM_PER_HZ),
            fallback_rpm: raw.auto_no_reading_hz.saturating_mul(Rpm::RPM_PER_HZ),
        }
    }
}

impl Calibration {
    /// Step of the 3H for a reading, 0 to 6, and whether it is near a limit. Step 1 is
    /// the intermediate speed, each later one has its place in the Auto table.
    pub(super) fn original_band(&self, pm: u16) -> (usize, bool) {
        if pm <= STOCK_CLEAN {
            return (0, pm > STOCK_CLEAN_AGAIN);
        }
        let limits = self.limits.into_iter();
        let above = limits.clone().filter(|limit| *limit < pm).count();
        let band = above.saturating_add(1);
        let near = limits.into_iter().any(|l| l.abs_diff(pm) <= STOCK_MARGIN);
        // The low step has no such margin.
        (band, near && band > 1)
    }

    pub(super) fn original_auto_rpm(&self, speeds: &[u16; AUTO_STEPS], step: usize) -> u16 {
        let speed = |i: usize| speeds.get(i).copied();
        let (Some(first), Some(second)) = (speed(0), speed(1)) else {
            return 0;
        };
        match step {
            0 => first,
            // The other speeds are the unit's. This one stays between them.
            1 => self.low_rpm.clamp(first, second),
            _ => speed(step.saturating_sub(1)).unwrap_or(0),
        }
    }
}

/// Validated speed values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpeedTable(pub(super) SpeedTableRaw);
impl SpeedTable {
    /// Validate monotonicity and require every frequency to fit the validated motor range.
    #[must_use]
    pub fn new(raw: SpeedTableRaw, motor: MotorParams) -> Option<Self> {
        let range = motor.min_run_hz()..=motor.max_hz().min(u16::MAX / Rpm::RPM_PER_HZ);
        let in_range = raw
            .manual_hz
            .into_iter()
            .chain(raw.favorite_hz)
            .chain([raw.sleep_hz, raw.auto_no_reading_hz, raw.auto_low_hz])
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
        {
            None
        } else {
            Some(Self(raw))
        }
    }
}
