//! Xiaomi 4 and 4 Pro share their slot table and manual speed encoding.
use super::{Entry, Slots};

pub(super) const PREFIX_LEN: usize = 0xf4;

/// 4 and 4 Pro use the same marker, including its terminating NUL.
pub const FOUR_MARKER: [u8; 16] = *b"smartmi_air_va2\0";
/// Reserved positions in the stock slot table all alias this address.
const PARKED: u16 = 0x1fe0;
/// Byte offsets in stock slot order on mb5 0023 and vb4 0027. Positions
/// without verified field boundaries remain unmapped in the writable codec.
pub const FOUR_ADDRESSES: [u16; 42] = [
    0x40, 0x44, PARKED, PARKED, 0x48, 0x4c, 0x50, 0x54, PARKED, 0x58, 0x60, 0x64, 0x68, 0x6c, 0x70,
    0x74, 0x78, 0x80, 0x84, 0x88, 0x8c, 0x90, 0x94, 0x98, PARKED, PARKED, PARKED, 0xa0, 0xa4, 0xa8,
    0xac, 0xb0, 0xb4, 0xb8, 0xc0, 0xc4, 0xc8, 0xe0, 0xcc, 0xd0, 0xd4, 0x00,
];

/// 4 and 4 Pro store mode and manual level together. Return the public
/// mode and manual level, with level zero outside of Manual.
#[must_use]
pub const fn decode_four_mode(stored: u32) -> Option<(u8, u8)> {
    match stored {
        0 => Some((0, 0)),
        1 => Some((1, 0)),
        3..=5 => Some((3, 6 - stored as u8)),
        6 => Some((2, 0)),
        _ => None,
    }
}

/// Reverse the persistent encoding, preserving the inverted manual order.
#[must_use]
pub const fn encode_four_mode(mode: u8, level: u8) -> Option<u32> {
    match (mode, level) {
        (0 | 1, _) => Some(mode as u32),
        (2, _) => Some(6),
        (3, 1..=3) => Some(6 - level as u32),
        _ => None,
    }
}

const MODE: usize = 0;
const BUZZER: usize = 1;
const POWER: usize = 5;
const CHILD_LOCK: usize = 7;
const FAVORITE: usize = 15;
const BRIGHTNESS: usize = 34;
pub(super) const IONIZER: usize = 35;

pub(super) const COUNTRY: usize = 23;
pub(super) const CLEANED_AIR: usize = 28;
pub(super) const PM25_SUM: usize = 29;
pub(super) const PM25_SAMPLES: usize = 30;
pub(super) const TEMP_UNIT: usize = 40;

pub(super) const SLOTS: Slots = Slots {
    power: POWER,
    mode: MODE,
    favorite: FAVORITE,
    brightness: BRIGHTNESS,
    buzzer: BUZZER,
    lock: Some(CHILD_LOCK),
};

pub(super) fn field(slot: usize) -> Option<Entry> {
    let address = *FOUR_ADDRESSES.get(slot)?;
    let (name, width, writable) = match slot {
        MODE => ("mode_and_level", 1, true),
        BUZZER => ("beep", 4, true),
        POWER => ("power", 4, true),
        CHILD_LOCK => ("child_lock", 4, true),
        FAVORITE => ("favorite_rpm", 4, true),
        COUNTRY => ("country", 4, true),
        27 => ("filter_use", 4, true),
        CLEANED_AIR => ("cleaned_air", 4, true),
        PM25_SUM => ("pm25_sum", 4, true),
        PM25_SAMPLES => ("pm25_samples", 4, true),
        BRIGHTNESS => ("brightness", 4, true),
        IONIZER => ("anion", 4, true),
        37 => ("serial", 20, false),
        TEMP_UNIT => ("temperature_unit", 4, true),
        4 | 6 | 9..=14 | 32 | 33 | 36 | 38 | 39 | 41 => ("setting", 4, false),
        _ => return None,
    };
    Some((name, address, width, writable))
}
