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
    /// Motor clocks at the shared PM2.5 anchors.
    pub auto_hz: [u16; AUTO_STEPS],
    /// Independent upper limits used by the air-quality indicator.
    pub indicator_limits: [u16; 5],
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
            Some(Self(raw))
        }
    }
}
