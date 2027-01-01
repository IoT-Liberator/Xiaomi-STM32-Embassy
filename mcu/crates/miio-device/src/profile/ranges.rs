//! Numeric property domains on the Xiaomi wire. Measurements describe the
//! firmware's reporting bounds and resolution. A sensor's physical range or
//! the set of values attainable after calibration is a separate question.
use core::ops::RangeInclusive;

use super::{Address, Dialect, Field, ModelProperty, Profile, model_state};
use crate::range::{Domain, Query};
use crate::wire_value::WireValue;
use crate::{DeviceState, EXTENSION_SERVICE, ParticleWords, V17Values, code};

/// Accepted range of a v17 speed write, in RPM.
pub const SPEED_RPM: RangeInclusive<i32> = 300..=2200;
/// Accepted range of a v17 filter lifetime write, in hours.
pub const FILTER_MAX_H: RangeInclusive<i32> = 2000..=6000;
/// Largest accepted v17 AQI heartbeat value.
pub const AQI_HEARTBEAT_MAX: i32 = 65_534;
/// Maximum identify duration accepted on 91:21, in seconds.
pub const IDENTIFY_MAX_S: u16 = 600;

pub(super) const PERCENT_MAX: u8 = 100;
pub(super) const WIDE_PM25_MAX: u16 = 1000;
pub(super) const TAG_HOURS_MAX: i32 = 10_000;
pub(super) const COARSE: RangeInclusive<u16> = 1..=100;
pub(super) const BAND_MAX: u8 = 5;
pub(super) const GAS_INDEX_MAX: u16 = 500;
pub(super) const DISPLAY_UNITS: RangeInclusive<i32> = 1..=2;

/// The v17 reporting table in µg/m³. The controller, lamps and filter
/// accounting use their own shared thresholds.
const V17_AQI_DEFAULTS: [u16; 5] = [35, 75, 115, 150, 250];

/// The v17 good threshold lies strictly between its fixed neighbours.
#[must_use]
pub fn aqi_good_range() -> RangeInclusive<i32> {
    let [low, _, high, ..] = V17_AQI_DEFAULTS;
    i32::from(low).saturating_add(1)..=i32::from(high).saturating_sub(1)
}

/// Effective limits shared by 13:4, 13:6 and 13:8. An erased or out-of-range
/// word selects the factory limit for reporting and stays intact in storage.
#[must_use]
pub fn v17_aqi_bands(stored: Option<u32>) -> [u16; 5] {
    let [first, default, third, fourth, fifth] = V17_AQI_DEFAULTS;
    let good = stored
        .and_then(|raw| u16::try_from(raw).ok())
        .filter(|&value| aqi_good_range().contains(&i32::from(value)))
        .unwrap_or(default);
    [first, good, third, fourth, fifth]
}

/// Controller limits selected with the product's speed and panel settings.
#[derive(Clone, Copy)]
pub struct Controls {
    /// Inclusive Manual levels, when Manual is available.
    pub manual_levels: Option<(u8, u8)>,
    /// Last Favorite index accepted by the controller.
    pub favorite_level_max: u8,
    /// Inclusive Favorite RPM accepted by the controller, before interlocks.
    pub favorite_rpm: Option<(u16, u16)>,
    /// Last brightness level accepted by the controller.
    pub brightness_max: u8,
}

impl Controls {
    pub(super) const fn mode_max(self) -> u8 {
        if self.manual_levels.is_some() { 3 } else { 2 }
    }

    pub(super) fn manual_accepts(self, level: u8) -> bool {
        self.manual_levels
            .is_some_and(|(min, max)| (min..=max).contains(&level))
    }

    fn manual_domain(self) -> Result<Domain, i32> {
        self.manual_levels
            .map(|(min, max)| integral(min, max))
            .ok_or(code::UNKNOWN)
    }

    fn favorite_rpm_domain(self) -> Result<Domain, i32> {
        self.favorite_rpm
            .map(|(min, max)| integral(min, max))
            .ok_or(code::UNKNOWN)
    }
}

fn integral(min: impl Into<i32>, max: impl Into<i32>) -> Domain {
    Domain {
        min: min.into(),
        max: max.into(),
        step: 1,
        decimals: 0,
    }
}

fn integers(bounds: RangeInclusive<i32>) -> Domain {
    integral(*bounds.start(), *bounds.end())
}

impl Profile {
    /// Resolve the domain without reading or writing hardware. Text, booleans,
    /// unbound or irregular properties, and unsupported operations have no
    /// numeric domain. A supported reading can be temporarily unavailable.
    ///
    /// # Errors
    /// Returns [`code::BAD_VALUE`] for a malformed query, [`code::UNKNOWN`]
    /// when the requested domain is unsupported, and [`code::FAILED`] if
    /// the current reading or prerequisite for a known domain is unavailable.
    pub fn range(&self, query: Query, view: &DeviceState) -> Result<Domain, i32> {
        if query.siid == 0 || query.piid == 0 || query.op > 1 {
            return Err(code::BAD_VALUE);
        }
        if query.siid == EXTENSION_SERVICE {
            return service91_range(query, view.service91.particles);
        }
        let address = (query.siid, query.piid);
        let field = self.field(address).ok_or(code::UNKNOWN)?;
        if query.op == 1 {
            return self.set_range(address, field, view);
        }
        let domain = self.get_range(field, view)?;
        available_domain(domain, self.value(field, view))
    }

    fn pm25_range(&self, view: &DeviceState) -> Result<Domain, i32> {
        let max = self.pm25_limit(view);
        match view.service91.sensor_kind {
            Some(0x42) if self.dialect == Dialect::V17 => {
                let capped = view.pm25_h42_limit.ok_or(code::FAILED)?;
                Ok(integral(0, max.min(capped)))
            }
            Some(0x42 | 0x43) => Ok(integral(0, max)),
            Some(0x44) => Ok(integral(
                self.h44_pm25(0).min(max),
                self.h44_pm25(max).min(max),
            )),
            _ => Err(code::FAILED),
        }
    }

    fn get_range(&self, field: Field, view: &DeviceState) -> Result<Domain, i32> {
        let domain = match field {
            Field::Pm25 => return self.pm25_range(view),
            Field::Temperature => {
                let bounds = self.temperatures();
                Domain {
                    decimals: 1,
                    ..integral(*bounds.start(), *bounds.end())
                }
            }
            Field::Humidity | Field::FilterLife => integral(0, PERCENT_MAX),
            Field::FilterHours => integral(0, self.hours_limit),
            Field::MotorRpm if self.rpm_limit < u16::MAX => integral(0, self.rpm_limit),
            Field::TargetRpm => integral(0, self.target_rpm_max()),
            Field::Brightness => integral(0, self.controls.brightness_max),
            Field::Mode => integral(0, self.controls.mode_max()),
            Field::Favorite => integral(0, self.controls.favorite_level_max),
            Field::Preset => return self.controls.manual_domain(),
            Field::Stored((13, 6)) => aqi_domain(&view.v17)?,
            Field::Stored((13, 9)) => integral(0, AQI_HEARTBEAT_MAX),
            Field::Stored((15, 12)) => integral(0, 1),
            Field::ModelSpecific(property) => return self.model_get_range(property),
            _ => return Err(code::UNKNOWN),
        };
        Ok(domain)
    }

    fn model_get_range(&self, property: ModelProperty) -> Result<Domain, i32> {
        Ok(match property {
            ModelProperty::Index => integral(*COARSE.start(), *COARSE.end()),
            ModelProperty::Band | ModelProperty::PmBand => integral(0, BAND_MAX),
            ModelProperty::Gas => integral(0, GAS_INDEX_MAX),
            ModelProperty::Units => integers(DISPLAY_UNITS),
            ModelProperty::FavoriteRpm => return self.controls.favorite_rpm_domain(),
            ModelProperty::FavoriteLevel => integral(0, model_state::NO_LEVEL),
            ModelProperty::FilterDays => integral(0, self.filter_days_limit.ok_or(code::UNKNOWN)?),
            ModelProperty::SpeedBand | ModelProperty::ManualLevel => {
                return self.controls.manual_domain();
            }
            ModelProperty::AirHold => integral(0, i32::MAX),
            ModelProperty::UsedHours => integral(0, self.hours_limit),
            ModelProperty::FilterHoursMax(hours) => integral(hours, hours),
            _ => return Err(code::UNKNOWN),
        })
    }

    fn set_range(&self, address: Address, field: Field, view: &DeviceState) -> Result<Domain, i32> {
        if self.dialect == Dialect::V17 {
            match address {
                (10, 8) => return Ok(integers(SPEED_RPM)),
                (15, 10) => return Err(code::UNKNOWN),
                _ => {}
            }
        }
        Ok(match field {
            Field::Brightness => integral(0, self.controls.brightness_max),
            Field::Mode => integral(0, self.controls.mode_max()),
            Field::Favorite => integral(0, self.controls.favorite_level_max),
            Field::Preset => return self.controls.manual_domain(),
            Field::Stored(address) if self.dialect == Dialect::V17 => {
                return v17_stored_set_range(address, view);
            }
            Field::ModelSpecific(property) => return self.model_set_range(property, view),
            _ => return Err(code::UNKNOWN),
        })
    }

    fn model_set_range(&self, property: ModelProperty, view: &DeviceState) -> Result<Domain, i32> {
        Ok(match property {
            ModelProperty::Units => integers(DISPLAY_UNITS),
            ModelProperty::FavoriteRpm => return self.controls.favorite_rpm_domain(),
            ModelProperty::FavoriteLevel => integral(0, self.controls.favorite_level_max),
            ModelProperty::SpeedBand | ModelProperty::ManualLevel => {
                return self.controls.manual_domain();
            }
            ModelProperty::Country => integral(i32::MIN, i32::MAX),
            ModelProperty::AirHold => integral(0, i32::MAX),
            ModelProperty::UsedHours | ModelProperty::SetUsedHours => {
                if !view.model_state.can_adjust_wear() {
                    return Err(code::FAILED);
                }
                integral(0, TAG_HOURS_MAX)
            }
            _ => return Err(code::UNKNOWN),
        })
    }
}

fn available_domain(domain: Domain, value: Option<WireValue>) -> Result<Domain, i32> {
    let value = match value {
        Some(WireValue::Num(n)) => i32::from(n),
        Some(WireValue::Deci(n)) => i32::from(n),
        Some(WireValue::Int(n)) => n,
        Some(WireValue::Big(n)) => i32::try_from(n).map_err(|_| code::FAILED)?,
        _ => return Err(code::FAILED),
    };
    checked_domain(domain, value)
}

fn checked_domain(domain: Domain, value: i32) -> Result<Domain, i32> {
    (domain.min..=domain.max)
        .contains(&value)
        .then_some(domain)
        .ok_or(code::FAILED)
}

/// Uniform numeric domains on service 91, shared by both MIIO transports.
/// Callers validate the query and negotiation before asking for a domain.
///
/// # Errors
/// Returns UNKNOWN for fields and directions outside the published range
/// contract. A supported field with no current reading returns FAILED.
pub fn service91_range(query: Query, words: ParticleWords) -> Result<Domain, i32> {
    use crate::service91_access::{Property, property};
    let field = property(query.piid);
    let domain = match (field, query.op) {
        // These are raw 16-bit fields. In particular H44 compatibility words
        // establish neither a calibrated mass range nor particle counts.
        (Property::Pm1 | Property::Pm10 | Property::SensorFan, 0) => integral(0, u16::MAX),
        (Property::Coarse, 0) => integral(*COARSE.start(), *COARSE.end()),
        (Property::Identify, 1) => return Ok(integral(0, IDENTIFY_MAX_S)),
        _ => return Err(code::UNKNOWN),
    };
    checked_domain(domain, i32::from(words.get(field).ok_or(code::FAILED)?))
}

fn aqi_domain(values: &V17Values) -> Result<Domain, i32> {
    values
        .aqi_bands
        .map(|_| integers(aqi_good_range()))
        .ok_or(code::FAILED)
}

fn v17_stored_set_range(address: Address, view: &DeviceState) -> Result<Domain, i32> {
    let values = &view.v17;
    if address == (13, 9) {
        return Ok(integral(0, AQI_HEARTBEAT_MAX));
    }
    if !matches!(
        address,
        (9, 1 | 2) | (10, 2 | 3 | 5..=7) | (13, 6) | (15, 1 | 11 | 12)
    ) {
        return Err(code::UNKNOWN);
    }
    if !values.settings_loaded {
        return Err(code::FAILED);
    }
    Ok(match address {
        (9, 1) => integers(FILTER_MAX_H),
        (9, 2) if view.model_state.tag_writable => {
            let lifetime = values.filter_max_h.ok_or(code::FAILED)?;
            integral(0, i32::try_from(lifetime).map_err(|_| code::UNKNOWN)?)
        }
        (10, _) => integers(SPEED_RPM),
        (13, 6) => integers(aqi_good_range()),
        (15, 1 | 11) => integral(i32::MIN, i32::MAX),
        (15, 12) if values.country == Some(1) => integral(0, 1),
        _ => return Err(code::FAILED),
    })
}
