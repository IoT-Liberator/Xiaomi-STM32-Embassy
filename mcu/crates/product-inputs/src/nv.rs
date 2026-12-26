//! Model-selected views of verified settings data. Capacities belong to the
//! board. A view needs only the occupied prefix and never clears unknown bytes.
//! Elite and Smartmi have no verified on-wire identity marker here, so their
//! selection must come from the board profile. Never use them for autodetection.
mod settings;
use crate::Model;
use purifier_profiles::Hardware;
use purifier_sensors::storage::{Codec, Field};
pub use settings::Stored;

/// 4 and 4 Pro use the same marker, including its terminating NUL.
pub const FOUR_MARKER: [u8; 16] = *b"smartmi_air_va2\0";
/// Start of the 4/4 Pro marker.
pub const MARKER_OFFSET: usize = 0x20;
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

/// Smartmi gas state in logical word order. The sixth slot precedes the
/// others in the slot table but follows the first five in EEPROM.
pub const GAS_SLOTS: [usize; 6] = [0x3a, 0x3b, 0x3c, 0x3d, 0x3e, 0x38];
/// First Smartmi gas-state byte. The 3H temperature setting has this address.
pub const GAS_OFFSET: usize = 0x02e0;
/// Smartmi gesture enable switch. Slot 3 immediately precedes it.
pub const GESTURE_ENABLE: usize = 4;

/// Offset, size and access of the identified fields. Only the 3H uses
/// the word map in `eeprom_3h`. Other products can reuse an address for
/// a different field or width.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout(Model);

impl Layout {
    /// Select a product profile explicitly.
    #[must_use]
    pub const fn new(model: Model) -> Self {
        Self(model)
    }

    /// Minimum prefix covering the mapped fields. This is not a capacity claim.
    #[must_use]
    pub const fn prefix_len(self) -> usize {
        match self.0.hardware() {
            Hardware::Mb3 => eeprom_3h::SIZE,
            Hardware::Meb1 => 0x161,
            Hardware::Mb5 | Hardware::Vb4 => 0xf4,
            Hardware::Za1 => GAS_OFFSET + 24,
        }
    }

    fn has_four_marker(image: &[u8]) -> bool {
        image[MARKER_OFFSET..MARKER_OFFSET + FOUR_MARKER.len()] == FOUR_MARKER
    }

    /// Whether a buffer contains the mapped prefix and, where known, the full marker.
    #[must_use]
    pub fn matches(self, image: &[u8]) -> bool {
        image.len() >= self.prefix_len()
            && match self.0.hardware() {
                Hardware::Mb3 => eeprom_3h::recognises(image),
                Hardware::Mb5 | Hardware::Vb4 => Self::has_four_marker(image),
                Hardware::Za1 | Hardware::Meb1 => {
                    !Self::has_four_marker(image) && !eeprom_3h::has_marker(image)
                }
            }
    }

    /// The original range for a mapped field, including read-only records.
    #[must_use]
    pub fn bytes(self, image: &[u8], slot: usize) -> Option<&[u8]> {
        if !self.matches(image) {
            return None;
        }
        let field = self.field(slot)?;
        let start = usize::from(field.address);
        image.get(start..start + usize::from(field.width))
    }

    /// Read one explicitly mapped scalar, respecting its width.
    #[must_use]
    pub fn read(self, image: &[u8], slot: usize) -> Option<u32> {
        self.decode(slot, self.bytes(image, slot)?)
    }

    /// Patch one scalar in a RAM image. Unknown, overlapping and read-only
    /// fields stay unchanged, as do neighbors of one-byte settings.
    #[must_use]
    pub fn write(self, image: &mut [u8], slot: usize, value: u32) -> bool {
        let Some(field) = self.field(slot) else {
            return false;
        };
        if !field.writable || field.width > 4 || !self.matches(image) {
            return false;
        }
        let start = usize::from(field.address);
        let Some(bytes) = image.get_mut(start..start + usize::from(field.width)) else {
            return false;
        };
        self.encode(slot, value, bytes)
    }

    /// Read the six-word state without decoding or rounding its floats.
    #[must_use]
    pub fn gas_state(self, image: &[u8]) -> Option<[u8; 24]> {
        if self.0.hardware() != Hardware::Za1 {
            return None;
        }
        image.get(GAS_OFFSET..GAS_OFFSET + 24)?.try_into().ok()
    }

    /// Update the six gas words together within one 32-byte page in RAM.
    #[must_use]
    pub fn write_gas_state(self, image: &mut [u8], state: &[u8; 24]) -> bool {
        if self.0.hardware() != Hardware::Za1 {
            return false;
        }
        let Some(out) = image.get_mut(GAS_OFFSET..GAS_OFFSET + 24) else {
            return false;
        };
        out.copy_from_slice(state);
        true
    }
}

impl Codec for Layout {
    fn recognises(&self, image: &[u8]) -> bool {
        self.matches(image)
    }
    fn record(&self, slot: usize) -> Option<&'static [usize]> {
        (self.0.hardware() == Hardware::Za1 && GAS_SLOTS.contains(&slot)).then_some(&GAS_SLOTS)
    }

    fn field(&self, slot: usize) -> Option<Field> {
        let (name, address, width, writable) = match self.0.hardware() {
            Hardware::Mb3 => {
                let (name, address, writable) = eeprom_3h::Cell::mapping(slot)?;
                (name, address, 4, writable)
            }
            // Logical identifiers follow the Elite startup-read sequence.
            Hardware::Meb1 => match slot {
                0 => ("power", 0, 1, true),
                1 => ("mode", 1, 1, true),
                2 => ("favorite_index", 2, 1, true),
                3 => ("manual_level", 3, 1, true),
                4 => ("brightness", 0x40, 1, true),
                5 => ("beep", 0x20, 1, true),
                6 => ("child_lock", 0x60, 1, true),
                7 => ("setting_140", 0x140, 1, false),
                8 => ("setting_e0", 0xe0, 1, false),
                9 => ("plasma", 0x81, 1, true),
                10 => ("no_plasma_in_sleep", 0x160, 1, true),
                11 => ("uv", 0x80, 1, true),
                12 => ("setting_c0", 0xc0, 4, false),
                13 => ("setting_100", 0x100, 1, false),
                14 => ("serial", 0x120, 20, false),
                _ => return None,
            },
            Hardware::Mb5 | Hardware::Vb4 => {
                let address = *FOUR_ADDRESSES.get(slot)?;
                let (name, width, writable) = match slot {
                    0 => ("mode_and_level", 1, true),
                    1 => ("beep", 4, true),
                    5 => ("power", 4, true),
                    7 => ("child_lock", 4, true),
                    15 => ("favorite_rpm", 4, true),
                    23 => ("country", 4, true),
                    27 => ("filter_use", 4, true),
                    28 => ("cleaned_air", 4, true),
                    29 => ("pm25_sum", 4, true),
                    30 => ("pm25_samples", 4, true),
                    34 => ("brightness", 4, true),
                    35 => ("anion", 4, true),
                    37 => ("serial", 20, false),
                    40 => ("temperature_unit", 4, true),
                    4 | 6 | 9..=14 | 32 | 33 | 36 | 38 | 39 | 41 => ("setting", 4, false),
                    _ => return None,
                };
                (name, address, width, writable)
            }
            Hardware::Za1 => match slot {
                0 => ("mode", 0x40, 1, true),
                3 => ("favorite_index", 0x44, 1, true),
                5 => ("use_time", 0x48, 4, true),
                6 => ("cleaned_air", 0x248, 4, true),
                7 => ("pm25_sum", 0x24c, 4, true),
                8 => ("pm25_samples", 0x250, 4, true),
                GESTURE_ENABLE => ("gestures", 0x45, 1, true),
                0x1c => ("brightness", 0x2a4, 1, true),
                0x1d => ("beep", 0x46, 1, true),
                0x3f => ("power", 0x1e0, 1, true),
                0x38 | 0x3a..=0x3e => {
                    let index = GAS_SLOTS.iter().position(|&s| s == slot)?;
                    ("gas_state", (GAS_OFFSET + 4 * index) as u16, 4, true)
                }
                _ => return None,
            },
        };
        Some(Field {
            name,
            address,
            width,
            writable,
        })
    }
}
