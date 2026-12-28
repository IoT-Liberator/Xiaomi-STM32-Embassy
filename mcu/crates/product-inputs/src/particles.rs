//! Project one validated driver measurement onto the channels consumed by the application.
use drv_pms::CoarseIndex;
/// One valid received frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sample {
    /// PM2.5 for Auto and display.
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
    /// The driver has already applied the sensor's calibration.
    pub fn from_measurement(reading: drv_pms::Sample) -> Self {
        let frame = reading.raw;
        Self {
            pm25: reading.pm25,
            coarse: reading.coarse,
            pm1: frame.compatibility_pm1(),
            pm10: frame.compatibility_pm10(),
            display_pm10: frame.physical_pm10(),
            fan: frame.fan_speed(),
        }
    }
}
