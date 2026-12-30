//! Stock 3H v17 property cache, encodings and report order.
use super::Values3h;
use crate::profile::{Address, Bindings, Field, ranges};
use crate::wire_value::{WireValue, big};
use Field::{
    Brightness, Buzzer, ChildLock, DisplayOn, Door, Fault, Favorite, FilterHours, FilterLife,
    Humidity, Mode, MotorRpm, Pm25, Power, Preset, TargetRpm, Temperature,
};

const fn stored(siid: u16, piid: u16) -> (Address, Field) {
    ((siid, piid), Field::Stored((siid, piid)))
}

pub(super) const REPORT: Bindings = &[
    ((2, 2), Power),
    ((2, 5), Mode),
    ((2, 4), Preset),
    ((10, 10), Favorite),
    ((3, 6), Pm25),
    ((3, 7), Humidity),
    ((3, 8), Temperature),
    ((2, 1), Fault),
    ((4, 3), FilterLife),
    ((4, 5), FilterHours),
    ((7, 1), ChildLock),
    ((6, 1), Brightness),
    ((5, 1), Buzzer),
    stored(12, 1),
    stored(13, 1),
    stored(13, 6),
    stored(14, 1),
    stored(15, 9),
    ((15, 10), Preset),
    stored(15, 12),
];

/// Addresses present in the GET cache but absent from `properties_changed`.
pub(super) const QUIET: Bindings = &[
    ((6, 6), DisplayOn),
    stored(9, 1),
    stored(9, 2),
    stored(10, 1),
    stored(10, 2),
    stored(10, 3),
    stored(10, 4),
    stored(10, 5),
    stored(10, 6),
    stored(10, 7),
    ((10, 8), MotorRpm),
    ((10, 9), TargetRpm),
    stored(13, 2),
    stored(13, 3),
    stored(13, 4),
    stored(13, 5),
    stored(13, 7),
    stored(13, 8),
    stored(13, 9),
    stored(14, 2),
    stored(14, 3),
    stored(14, 4),
    stored(14, 5),
    stored(15, 1),
    stored(15, 2),
    stored(15, 3),
    stored(15, 4),
    ((15, 5), Door),
    stored(15, 6),
    stored(15, 8),
    stored(15, 11),
];

/// Values from [`Values3h`], in the v17 formats.
pub(super) fn value_3h(siid: u16, piid: u16, ext: &Values3h) -> Option<WireValue> {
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
            .and_then(|bands @ [_, good, ..]| {
                ranges::aqi_good_range(bands)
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
