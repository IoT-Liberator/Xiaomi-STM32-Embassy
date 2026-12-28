//! Historical radio and display conversions. The driver owns every sensor
//! decision, including hot swap, calibration, timestamps and status validation.
use super::Model;
use drv_pms::{CoarseIndex, Kind};
use purifier_profiles::Hardware;
/// One valid received frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sample {
    /// Profile-adjusted PM2.5.
    pub pm25: u16,
    /// Unitless coarse-particle index, only when present and usable.
    pub coarse: Option<CoarseIndex>,
    /// Service 91:10 compatibility value from [`drv_pms::Reading::compatibility_pm1`].
    pub pm1: Option<u16>,
    /// Service 91:11 compatibility value from [`drv_pms::Reading::compatibility_pm10`].
    pub pm10: Option<u16>,
    /// H42 PM10 in µg/m³ from [`drv_pms::Reading::physical_pm10`].
    pub display_pm10: Option<u16>,
    /// Speed of the sensor's own fan, only from an H42 sensor.
    pub fan: Option<u16>,
}

impl Sample {
    /// Apply only the reporting range of the original host contract.
    pub fn from_measurement(model: Model, reading: drv_pms::Sample) -> Self {
        let frame = reading.raw;
        let raw = reading.pm25;
        let pm25 = match (model.hardware(), frame.kind()) {
            (Hardware::Meb1, Kind::H44) => raw.clamp(1, 600),
            (Hardware::Za1, Kind::H44) => raw.max(1),
            (Hardware::Mb3, Kind::H42) => frame.reported_pm25(),
            (_, Kind::H42) => drv_pms::stock_h42(raw),
            _ => raw,
        };
        Self {
            pm25,
            coarse: reading.coarse,
            pm1: frame.compatibility_pm1(),
            pm10: frame.compatibility_pm10(),
            display_pm10: frame.physical_pm10(),
            fan: frame.fan_speed(),
        }
    }
}
