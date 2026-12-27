//! Elite settings in startup-read order. Unidentified fields stay read-only.
use super::{Entry, Slots};

pub(super) const PREFIX_LEN: usize = 0x161;

const POWER: usize = 0;
const MODE: usize = 1;
const FAVORITE: usize = 2;
pub(super) const MANUAL_LEVEL: usize = 3;
const BRIGHTNESS: usize = 4;
const BUZZER: usize = 5;
const CHILD_LOCK: usize = 6;
pub(super) const PLASMA: usize = 9;
pub(super) const NO_PLASMA_IN_SLEEP: usize = 10;
pub(super) const UV: usize = 11;

pub(super) const SLOTS: Slots = Slots {
    power: POWER,
    mode: MODE,
    favorite: FAVORITE,
    brightness: BRIGHTNESS,
    buzzer: BUZZER,
    lock: Some(CHILD_LOCK),
};

pub(super) fn field(slot: usize) -> Option<Entry> {
    Some(match slot {
        POWER => ("power", 0, 1, true),
        MODE => ("mode", 1, 1, true),
        FAVORITE => ("favorite_index", 2, 1, true),
        MANUAL_LEVEL => ("manual_level", 3, 1, true),
        BRIGHTNESS => ("brightness", 0x40, 1, true),
        BUZZER => ("beep", 0x20, 1, true),
        CHILD_LOCK => ("child_lock", 0x60, 1, true),
        7 => ("setting_140", 0x140, 1, false),
        8 => ("setting_e0", 0xe0, 1, false),
        PLASMA => ("plasma", 0x81, 1, true),
        NO_PLASMA_IN_SLEEP => ("no_plasma_in_sleep", 0x160, 1, true),
        UV => ("uv", 0x80, 1, true),
        12 => ("setting_c0", 0xc0, 4, false),
        13 => ("setting_100", 0x100, 1, false),
        14 => ("serial", 0x120, 20, false),
        _ => return None,
    })
}
