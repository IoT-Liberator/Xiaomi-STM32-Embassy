//! Project the same accepted pair at the precision expected by the appliance.
//! Keep raw words until this point so the two rounding paths never round twice.
use super::{AllOnes, Measurement, Reading};

const MAX_RAW: i32 = u16::MAX as i32;
const MAX_RH_PERMILLE: i32 = 1000;

/// Inclusive relative-humidity bounds after converting permille to whole percent.
pub const HUMIDITY_PERCENT: (i32, i32) = (0, MAX_RH_PERMILLE / 10);

impl Measurement {
    /// Sensor precision used by the local humidity compensation algorithm.
    /// The product may present a coarser reading of this same sample.
    #[must_use]
    pub fn tenths(self) -> Reading {
        Publication::MilliUnits.project(self)
    }
}

/// Quantization of the reported values, independent of the sensor transaction.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Publication {
    /// Scale both channels in thousandths with truncating shifts, then convert to tenths.
    MilliUnits,
    /// Truncate temperature toward zero and RH to whole percent.
    WholePercent,
}

impl Publication {
    const fn temperature_decic(self, t: i32) -> i32 {
        match self {
            Self::MilliUnits => (((t * 21875) >> 13) - 45000) / 100,
            Self::WholePercent => (t * 1750 - 450 * MAX_RAW) / MAX_RAW,
        }
    }

    /// Whole-degree limits after rejecting any sentinel and applying this projection.
    #[must_use]
    pub const fn temperature_c(self, all_ones: AllOnes) -> (i32, i32) {
        let max = match all_ones {
            AllOnes::Accept => MAX_RAW,
            AllOnes::Reject => MAX_RAW - 1,
        };
        (
            self.temperature_decic(0) / 10,
            self.temperature_decic(max) / 10,
        )
    }

    /// Preserve signed arithmetic through conversion, then clamp humidity.
    #[must_use]
    pub fn project(self, sample: Measurement) -> Reading {
        let h = i32::from(sample.humidity);
        let rh = match self {
            Self::MilliUnits => (((h * 15625) >> 13) - 6000) / 100,
            Self::WholePercent => (h * 125 / MAX_RAW - 6) * 10,
        };
        Reading {
            temp_decic: self.temperature_decic(i32::from(sample.temperature)) as i16,
            rh_permille: rh.clamp(0, MAX_RH_PERMILLE) as u16,
        }
    }
}
