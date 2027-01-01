//! MIIO v17 property cache and encodings.
use super::V17Values;
use crate::profile::ranges;
use crate::wire_value::{WireValue, big};
/// Values from [`V17Values`], in the v17 formats.
pub(super) fn value(siid: u16, piid: u16, ext: &V17Values) -> Option<WireValue> {
    match (siid, piid) {
        (9, 1) => ext.filter_max_h.and_then(big),
        (9, 2) => ext.filter_use_h.and_then(big),
        (10, 1..=7) => {
            let speeds = ext.speeds?;
            speeds
                .get(usize::from(piid).checked_sub(1)?)
                .copied()
                .and_then(big)
        }
        (12, 1) => ext.use_time_s.and_then(big),
        (13, 1) => ext.purify_volume.and_then(big),
        (13, 2) => {
            let samples = ext.aqi_samples?;
            big(ext.aqi_sum?.checked_div(samples).unwrap_or(0))
        }
        (13, 3) => ext.aqi_samples.and_then(big),
        (13, 4) => ext.aqi_bands.map(WireValue::Bands),
        (13, 5) => Some(WireValue::Word(if ext.aqi_level.is_some() {
            "ready"
        } else {
            "waiting"
        })),
        (13, 6) => ext
            .aqi_bands
            .and_then(|[_, good, ..]| {
                ranges::aqi_good_range()
                    .contains(&i32::from(good))
                    .then_some(good)
            })
            .map(WireValue::Num),
        (13, 7) => Some(WireValue::Num(u16::from(ext.aqi_level.is_none()))),
        (13, 8) => Some(WireValue::Num(u16::from(ext.aqi_level.unwrap_or(0)))),
        (13, 9) => Some(WireValue::Int(ext.aqi_heartbeat)),
        (14, 1) => ext.tag_uid.map(WireValue::Uid),
        (14, 2..=5) => {
            let Some(pages) = ext.tag_pages else {
                // v17 starts these at "0:0:0:0" until a tag is read.
                return Some(WireValue::Page([0; 4]));
            };
            let start = usize::from(piid.checked_sub(2)?).checked_mul(4)?;
            let page: [u8; 4] = pages.get(start..start.checked_add(4)?)?.try_into().ok()?;
            Some(WireValue::Page(page))
        }
        (15, 1) => ext.app_extra.map(WireValue::Int),
        (15, 2 | 11) => ext.country.map(WireValue::Int),
        (15, 3) => Some(WireValue::Int(ext.channel)),
        (15, 4) => ext.cola.map(WireValue::Cola),
        (15, 6) => Some(WireValue::Num(u16::from(ext.reboot_cause))),
        (15, 8) => ext.hw_version.map(WireValue::Int),
        (15, 9) => ext.i2c_errors.and_then(big),
        // Out-of-range words (an erased EEPROM) are no value: the host refuses them.
        (15, 12) => ext
            .temp_unit
            .filter(|unit| (0..=1).contains(unit))
            .map(WireValue::Int),
        _ => None,
    }
}
