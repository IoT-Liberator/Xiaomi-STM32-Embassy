//! Smartmi settings and gas history. Slot 0x60 forms a one-shot handoff with
//! 0x47. Leave both untouched when changing ordinary child-lock state.
use super::{Entry, Slots};

pub(super) const PREFIX_LEN: usize = GAS_OFFSET + 24;

/// Smartmi gas state in logical word order. The sixth slot precedes the
/// others in the slot table but follows the first five in EEPROM.
pub const GAS_SLOTS: [usize; 6] = [0x3a, 0x3b, 0x3c, 0x3d, 0x3e, 0x38];
/// First Smartmi gas-state byte. The 3H temperature setting has this address.
pub const GAS_OFFSET: usize = 0x02e0;
/// Smartmi gesture enable switch. Slot 3 immediately precedes it.
pub const GESTURE_ENABLE: usize = 4;

const POWER: usize = 0x3f;
const MODE: usize = 0;
const FAVORITE: usize = 3;
const BRIGHTNESS: usize = 0x1c;
const BUZZER: usize = 0x1d;

pub(super) const USE_TIME: usize = 5;
pub(super) const CLEANED_AIR: usize = 6;
pub(super) const PM25_SUM: usize = 7;
pub(super) const PM25_SAMPLES: usize = 8;

pub(super) const SLOTS: Slots = Slots {
    power: POWER,
    mode: MODE,
    favorite: FAVORITE,
    brightness: BRIGHTNESS,
    buzzer: BUZZER,
    lock: None,
};

pub(super) fn field(slot: usize) -> Option<Entry> {
    Some(match slot {
        MODE => ("mode", 0x40, 1, true),
        FAVORITE => ("favorite_index", 0x44, 1, true),
        USE_TIME => ("use_time", 0x48, 4, true),
        CLEANED_AIR => ("cleaned_air", 0x248, 4, true),
        PM25_SUM => ("pm25_sum", 0x24c, 4, true),
        PM25_SAMPLES => ("pm25_samples", 0x250, 4, true),
        GESTURE_ENABLE => ("gestures", 0x45, 1, true),
        BRIGHTNESS => ("brightness", 0x2a4, 1, true),
        BUZZER => ("beep", 0x46, 1, true),
        POWER => ("power", 0x1e0, 1, true),
        _ => {
            let index = GAS_SLOTS.iter().position(|&s| s == slot)?;
            ("gas_state", (GAS_OFFSET + 4 * index) as u16, 4, true)
        }
    })
}
