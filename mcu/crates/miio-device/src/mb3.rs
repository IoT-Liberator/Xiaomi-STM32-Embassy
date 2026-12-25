//! Stock 3H v17 property cache, encodings and report order.
use super::{Ext, View, code};
use crate::wire_value::{Spell, big};

pub(super) const FIELDS: [(u16, u16); 20] = [
    (2, 2),
    (2, 5),
    (2, 4),
    (10, 10),
    (3, 6),
    (3, 7),
    (3, 8),
    (2, 1),
    (4, 3),
    (4, 5),
    (7, 1),
    (6, 1),
    (5, 1),
    (12, 1),
    (13, 1),
    (13, 6),
    (14, 1),
    (15, 9),
    (15, 10),
    (15, 12),
];

pub(super) fn lookup(siid: u16, piid: u16, view: &View) -> Result<Spell, i32> {
    if !listed(siid, piid) {
        return Err(code::NOT_FOUND);
    }
    value_of(siid, piid, view)
        .or_else(|| ext_value(siid, piid, &view.ext))
        .ok_or(code::FAILED)
}

/// The v17 property list (GET cache keys of `0x08010168` and `0x08010470`).
const fn listed(siid: u16, piid: u16) -> bool {
    matches!(
        (siid, piid),
        (2, 1 | 2 | 4 | 5)
            | (3, 6..=8)
            | (4, 3 | 5)
            | (5 | 7 | 12, 1)
            | (6, 1 | 6)
            | (9, 1 | 2)
            | (10, 1..=10)
            | (13, 1..=9)
            | (14, 1..=5)
            | (15, 1..=6 | 8..=12)
    )
}

/// Values from [`Ext`], in the v17 formats.
fn ext_value(siid: u16, piid: u16, ext: &Ext) -> Option<Spell> {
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
        (13, 4) => ext.aqi_bands.map(Spell::Bands),
        (13, 5) => Some(Spell::Word(if ext.aqi_level.is_some() {
            "ready"
        } else {
            "waiting"
        })),
        (13, 6) => ext
            .aqi_bands
            .map(|[_, good, ..]| good)
            .filter(|good| (36..=114).contains(good))
            .map(Spell::Num),
        (13, 7) => Some(Spell::Num(u16::from(ext.aqi_level.is_none()))),
        (13, 8) => Some(Spell::Num(u16::from(ext.aqi_level.unwrap_or(0)))),
        (13, 9) => Some(Spell::Int(ext.aqi_heartbeat)),
        (14, 1) => ext.tag_uid.map(Spell::Uid),
        (14, 2..=5) => {
            let Some(pages) = ext.tag_pages else {
                // v17 starts these at "0:0:0:0" until a tag is read.
                return Some(Spell::Page([0; 4]));
            };
            let start = usize::from(piid.checked_sub(2)?).checked_mul(4)?;
            let page: [u8; 4] = pages.get(start..start.checked_add(4)?)?.try_into().ok()?;
            Some(Spell::Page(page))
        }
        (15, 1) => ext.app_extra.map(Spell::Int),
        (15, 2 | 11) => ext.country.map(Spell::Int),
        (15, 3) => Some(Spell::Int(ext.channel)),
        (15, 4) => ext.cola.map(Spell::Cola),
        (15, 6) => Some(Spell::Num(u16::from(ext.reboot_cause))),
        (15, 8) => ext.hw_version.map(Spell::Int),
        (15, 9) => ext.i2c_errors.and_then(big),
        // Out-of-range words (an erased EEPROM) are no value: the host refuses them.
        (15, 12) => ext
            .temp_unit
            .filter(|unit| (0..=1).contains(unit))
            .map(Spell::Int),
        _ => None,
    }
}

fn value_of(siid: u16, piid: u16, view: &View) -> Option<Spell> {
    match (siid, piid) {
        // Display on: anything but brightness 2 (off).
        (6, 6) if view.brightness <= 2 => Some(Spell::Bool(view.brightness != 2)),
        // The hosts take 0–3000 rpm; a reading beyond it (a tach glitch) is no value.
        (10, 8) => view.motor_rpm.filter(|rpm| *rpm <= 3000).map(Spell::Num),
        (10, 9) => view
            .motor_set_rpm
            .filter(|rpm| *rpm <= 3000)
            .map(Spell::Num),
        (15, 5) => Some(Spell::Bool(view.door_open)),
        (2, 2) => Some(Spell::Bool(view.power)),
        (2, 5) if view.mode <= 3 => Some(Spell::Num(u16::from(view.mode))),
        // 15:10, the manual level, is the same number.
        (2, 4) | (15, 10) if (1..=3).contains(&view.preset) => {
            Some(Spell::Num(u16::from(view.preset)))
        }
        // v17 says 15 for a favorite speed that is not in the list; the hosts take 0–14 only and
        // refuse the whole report, so the controller's level stands in for it.
        (10, 10) => match view.ext.favorite_index {
            Some(index) if index <= 14 => Some(Spell::Num(u16::from(index))),
            _ if view.favorite <= 14 => Some(Spell::Num(u16::from(view.favorite))),
            _ => None,
        },
        // Stock reports 0–600; a higher reading goes out as 600, with success. An extended host
        // takes the sensor's whole range.
        (3, 6) => view
            .pm25
            .map(|value| Spell::Num(value.min(if view.pm25_wide { 1000 } else { 600 }))),
        (3, 7) => view
            .humidity
            .filter(|value| *value <= 100)
            .map(|value| Spell::Num(u16::from(value))),
        (3, 8) => view
            .temp_deci
            .filter(|value| (-400..=1250).contains(value))
            .map(Spell::Deci),
        (2, 1) if view.fault <= 5 => Some(Spell::Num(u16::from(view.fault))),
        (4, 3) => view
            .filter_life
            .filter(|value| *value <= 100)
            .map(|value| Spell::Num(u16::from(value))),
        (4, 5) => view
            .filter_hours
            .filter(|value| *value <= 10_000)
            .map(Spell::Num),
        (7, 1) => Some(Spell::Bool(view.child_lock)),
        (6, 1) if view.brightness <= 2 => Some(Spell::Num(u16::from(view.brightness))),
        (5, 1) => Some(Spell::Bool(view.buzzer)),
        _ => None,
    }
}
