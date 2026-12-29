//! The 3H speed calibration in whole Hz and its PM2.5 display bands. The board
//! crate and the settings memory supply the values, [`crate::Controller`] reads them.
use crate::MotorParams;
use crate::profile::Rpm;
use crate::settings::FAVORITE_LEVEL_MAX;

/// Number of calibrated Auto speeds.
pub const AUTO_STEPS: usize = crate::curve::ANCHORS;
/// Number of favorite levels (zero through `FAVORITE_LEVEL_MAX`).
pub const FAVORITE_LEVELS: usize = FAVORITE_LEVEL_MAX as usize + 1;
/// Unvalidated speed values, as the board supplies them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpeedTableRaw {
    /// Manual frequencies for levels one through three.
    pub manual_hz: [u16; 3],
    /// Sleep frequency.
    pub sleep_hz: u16,
    /// Frequency for each favorite level, zero through `FAVORITE_LEVEL_MAX`, non-decreasing.
    pub favorite_hz: [u16; FAVORITE_LEVELS],
    /// Factory levels in whole Hz, including the two Auto endpoints.
    pub auto_hz: [u16; AUTO_STEPS],
    /// Independent upper limits used by the air-quality indicator.
    pub indicator_limits: [u16; 5],
}
/// Validated speed values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpeedTable {
    pub(super) raw: SpeedTableRaw,
    pub(super) auto_rpm: [u16; AUTO_STEPS],
}

impl SpeedTable {
    /// A board that supplies only whole clock Hz uses that precision for scaling.
    #[must_use]
    pub fn new(raw: SpeedTableRaw, motor: MotorParams) -> Option<Self> {
        Self::validate(&raw, motor)?;
        let [low, .., high] = raw.auto_hz;
        let auto_rpm =
            crate::curve::auto_targets(low, high).map(|hz| hz.saturating_mul(Rpm::RPM_PER_HZ));
        Some(Self { raw, auto_rpm })
    }

    /// Keep the unit's EEPROM endpoints in nominal RPM until after scaling.
    /// The original clock table still determines Manual and Sleep speeds.
    #[must_use]
    pub fn from_level_rpm(
        mut raw: SpeedTableRaw,
        motor: MotorParams,
        levels: [u16; AUTO_STEPS],
    ) -> Option<Self> {
        let minimum = motor.min_run_hz().checked_mul(Rpm::RPM_PER_HZ)?;
        let maximum = motor.max_hz().saturating_mul(Rpm::RPM_PER_HZ);
        let rpm = levels.map(|v| v.clamp(minimum, maximum));
        let [low, .., high] = rpm;
        if low > high {
            return None;
        }
        raw.auto_hz = rpm.map(|v| v / Rpm::RPM_PER_HZ);
        let [sleep, one, _, two, three, _] = raw.auto_hz;
        raw.sleep_hz = sleep;
        raw.manual_hz = [one, two, three];
        Self::validate(&raw, motor)?;
        let auto_rpm = crate::curve::auto_targets(low, high);
        Some(Self { raw, auto_rpm })
    }

    /// Check the entire factory table before deriving any speed.
    fn validate(raw: &SpeedTableRaw, motor: MotorParams) -> Option<()> {
        let range = motor.min_run_hz()..=motor.max_hz().min(u16::MAX / Rpm::RPM_PER_HZ);
        let in_range = raw
            .manual_hz
            .into_iter()
            .chain(raw.favorite_hz)
            .chain([raw.sleep_hz])
            .chain(raw.auto_hz)
            .all(|hz| range.contains(&hz));
        let [low, medium, high] = raw.manual_hz;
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
            || raw.auto_hz.contains(&0)
            || !raw.auto_hz.is_sorted()
            || raw.indicator_limits.contains(&0)
            || raw
                .indicator_limits
                .windows(2)
                .any(|pair| matches!(pair, [a, b] if a >= b))
        {
            None
        } else {
            Some(())
        }
    }
}
