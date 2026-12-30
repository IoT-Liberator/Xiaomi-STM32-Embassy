//! Settings observed on the two 3C revisions and the 4 Lite. The board,
//! never an EEPROM signature, selects the format. Only the mapped fields
//! are read. The image is neither initialized nor repaired here.
//!
//! Power is deliberately absent. Start off without
//! altering the original bytes. When reverting to stock, mb4 can start
//! powered from its own saved request. Reverting does not guarantee Off.

mod filter;
use core::task::Poll;
use filter::Format;
use purifier_core::{Setting, xmodem::crc};
use purifier_profiles::segmented::{DIRECT_FAVORITE_RPM, PropertyLayout};

/// EEPROM and controller operations performed by the same polled owner.
/// A pending transfer resumes on the next pass, without waiting on the bus.
pub trait Port {
    /// Random read with a two-byte word address, high byte first.
    fn read(&mut self, address: u16, bytes: &mut [u8]) -> Poll<bool>;
    /// One page write. Completion only indicates transfer to the EEPROM.
    fn program(&mut self, address: u16, bytes: &[u8]) -> Poll<bool>;
    /// Restore the independently verified counter, unless already reset.
    fn restore_filter(&mut self, seconds: u32);
    /// Return a checkpoint in weighted seconds, or None for unknown usage.
    fn filter_checkpoint(&self, saved: u32) -> Option<u32>;
    /// False only for a preference already owned by an accepted request.
    fn can_restore(&self, preference: &Preference) -> bool;
    /// Restore one validated setting through the controller's numeric API.
    fn restore(&mut self, property: (u16, u16), value: u16) -> bool;
    /// Read the latest accepted request, including changes made by the keys.
    fn requested(&self, property: (u16, u16)) -> Option<u16>;
}

/// Who remembers an accepted request while the EEPROM is being read.
#[derive(Clone, Copy)]
pub enum SettingOwner {
    /// A shared controller preference, including either Favorite encoding.
    Controller(Setting),
    /// The panel owns its temperature scale.
    TemperatureUnit,
}

/// One validated preference in the board's sparse record map.
#[derive(Clone, Copy)]
pub struct Preference {
    /// Owner of the corresponding live setting.
    pub owner: SettingOwner,
    address: u16,
    property: (u8, u8),
    width: u8,
    min: u16,
    max: u16,
}

impl Preference {
    const fn new(
        address: u16,
        property: (u8, u8),
        owner: SettingOwner,
        width: u8,
        min: u16,
        max: u16,
    ) -> Self {
        Self {
            owner,
            address,
            property,
            width,
            min,
            max,
        }
    }

    /// Numeric MIoT address of the stored preference.
    pub fn property(self) -> (u16, u16) {
        (u16::from(self.property.0), u16::from(self.property.1))
    }

    fn accepts(self, value: u16) -> bool {
        (self.min..=self.max).contains(&value)
    }

    // One byte on the 4 Lite. Both 3Cs append a little-endian CRC-16/XMODEM
    // to the value. Favorite RPM itself occupies two little-endian bytes.
    fn decode(self, bytes: &[u8]) -> Option<u16> {
        let value = match bytes {
            [byte] => u16::from(*byte),
            [payload @ .., lo, hi] if crc(payload) == u16::from_le_bytes([*lo, *hi]) => {
                match payload {
                    [byte] => u16::from(*byte),
                    [lo, hi] => u16::from_le_bytes([*lo, *hi]),
                    _ => return None,
                }
            }
            _ => return None,
        };
        (bytes.len() == usize::from(self.width) && self.accepts(value)).then_some(value)
    }

    fn encode(self, value: u16, bytes: &mut [u8]) {
        if self.width == 1 {
            bytes[0] = value as u8;
        } else {
            let (payload, checksum) = bytes.split_at_mut(usize::from(self.width) - 2);
            payload.copy_from_slice(&value.to_le_bytes()[..payload.len()]);
            checksum.copy_from_slice(&crc(payload).to_le_bytes());
        }
    }
}

use SettingOwner::{Controller, TemperatureUnit};

// Offset, numeric property, owner, total record size, minimum and maximum.
// The sparse maps exclude the filter counters and all unidentified fields.
const DIRECT_RPM: &[Preference] = &[
    Preference::new(0x20, (6, 1), Controller(Setting::Buzzer), 3, 0, 1),
    Preference::new(0x60, (7, 2), Controller(Setting::Brightness), 3, 0, 8),
    Preference::new(0xa0, (2, 4), Controller(Setting::Mode), 3, 0, 2),
    Preference::new(
        0x100,
        (9, 3),
        Controller(Setting::Favorite),
        4,
        *DIRECT_FAVORITE_RPM.start() as u16,
        *DIRECT_FAVORITE_RPM.end() as u16,
    ),
];
const INDEXED: &[Preference] = &[
    Preference::new(0x0b, (2, 4), Controller(Setting::Mode), 1, 0, 2),
    Preference::new(0x0c, (6, 1), Controller(Setting::Buzzer), 1, 0, 1),
    Preference::new(0x11, (13, 2), Controller(Setting::Brightness), 1, 0, 2),
    Preference::new(0x12, (9, 11), Controller(Setting::Favorite), 1, 0, 14),
    Preference::new(0x15, (8, 1), Controller(Setting::ChildLock), 1, 0, 1),
    Preference::new(0x18, (14, 1), TemperatureUnit, 1, 1, 2),
];

#[derive(Clone, Copy)]
enum Phase {
    ReadFilter,
    VerifyFilter,
    WriteFilter,
    ConfirmFilter,
    Load,
    Verify,
    Restore,
    Track,
    Program(u16),
    Confirm(u16),
    Held,
}

/// Single-owner synchronization, with at most one record in flight.
/// A failed transfer or verification keeps the controller volatile until
/// the next boot. Never rewrite a value whose programming outcome is unknown.
pub struct Records {
    fields: &'static [Preference],
    confirmed: [u16; INDEXED.len()],
    bytes: [u8; 6],
    filter: Format,
    filter_seconds: Option<u32>,
    preferences: bool,
    invalid: bool,
    cursor: usize,
    phase: Phase,
}

impl Records {
    /// Select the format explicitly from the board's property layout.
    pub fn new(layout: PropertyLayout) -> Self {
        Self {
            fields: match layout {
                PropertyLayout::DirectRpm => DIRECT_RPM,
                PropertyLayout::Indexed => INDEXED,
            },
            confirmed: [0; INDEXED.len()],
            bytes: [0; 6],
            filter: layout.into(),
            filter_seconds: None,
            preferences: true,
            invalid: false,
            cursor: 0,
            phase: Phase::ReadFilter,
        }
    }

    fn advance(&mut self, on_wrap: Phase) {
        self.cursor += 1;
        if self.cursor == self.fields.len() {
            self.cursor = 0;
            self.phase = on_wrap;
        }
    }

    /// True on an invalid settings record, a bus fault or a failed readback.
    /// A valid but superseded boot snapshot is not a storage fault.
    pub fn faulted(&self) -> bool {
        self.invalid || matches!(self.phase, Phase::Held)
    }

    /// The caller can pace scans of live settings independently of I²C.
    pub fn tracking(&self) -> bool {
        matches!(self.phase, Phase::Track)
    }

    // A transfer failure stops all writes. An invalid preference still
    // leaves independent filter accounting available.
    fn reject_preferences(&mut self) {
        self.invalid = true;
        self.preferences = false;
        self.cursor = 0;
        self.phase = Phase::Track;
    }

    fn filter_step(&mut self, port: &mut impl Port) {
        let (address, bytes) = self.filter.record(&mut self.bytes);
        if matches!(self.phase, Phase::WriteFilter) {
            self.phase = match port.program(address, bytes) {
                Poll::Pending => return,
                Poll::Ready(true) => Phase::ConfirmFilter,
                Poll::Ready(false) => Phase::Held,
            };
            return;
        }
        let Poll::Ready(ok) = port.read(address, bytes) else {
            return;
        };
        let seconds = self.filter.decode(bytes);
        if !ok {
            self.phase = Phase::Held;
        } else if matches!(self.phase, Phase::ReadFilter) {
            self.filter_seconds = seconds;
            self.phase = Phase::VerifyFilter;
        } else if matches!(self.phase, Phase::VerifyFilter) {
            if seconds != self.filter_seconds {
                self.filter_seconds = None;
            } else if let Some(value) = seconds {
                port.restore_filter(value);
            }
            self.phase = Phase::Load;
        } else if seconds == self.filter_seconds {
            self.phase = Phase::Track;
        } else {
            self.phase = Phase::Held;
        }
    }

    /// Advance one transfer or one controller pass. Both startup reads
    /// must agree before the first restore. Comparing decoded records is
    /// exact because each accepted value has one valid byte representation.
    /// During restoration, `Port::can_restore` grants each untouched field
    /// and `Port::restore` updates that field and its report baseline.
    /// Returns true when that pass completes. During tracking, only matching
    /// readback in `Phase::Confirm` advances the confirmed value.
    pub fn step(&mut self, port: &mut impl Port) -> bool {
        if matches!(self.phase, Phase::Track) && self.cursor == 0 {
            if let Some(saved) = self.filter_seconds
                && let Some(next) = port.filter_checkpoint(saved)
                && next != saved
            {
                let (_, bytes) = self.filter.record(&mut self.bytes);
                self.filter.encode(next, bytes);
                self.filter_seconds = self.filter.decode(bytes);
                self.phase = Phase::WriteFilter;
                return false;
            }
            if !self.preferences {
                return false;
            }
        }
        let field = self.fields[self.cursor];
        let saved = &mut self.confirmed[self.cursor];
        let bytes = &mut self.bytes[..usize::from(field.width)];
        match self.phase {
            Phase::ReadFilter | Phase::VerifyFilter | Phase::WriteFilter | Phase::ConfirmFilter => {
                self.filter_step(port)
            }
            Phase::Load | Phase::Verify | Phase::Confirm(_) => {
                let Poll::Ready(ok) = port.read(field.address, bytes) else {
                    return false;
                };
                let Some(value) = field.decode(bytes).filter(|_| ok) else {
                    if ok && !matches!(self.phase, Phase::Confirm(_)) {
                        self.reject_preferences();
                    } else {
                        self.phase = Phase::Held;
                    }
                    return false;
                };
                match self.phase {
                    Phase::Load => {
                        *saved = value;
                        self.advance(Phase::Verify);
                    }
                    Phase::Verify if value == *saved => self.advance(Phase::Restore),
                    Phase::Confirm(sent) if value == sent => {
                        *saved = sent;
                        self.phase = Phase::Track;
                        self.advance(Phase::Track);
                    }
                    Phase::Verify => self.reject_preferences(),
                    _ => self.phase = Phase::Held,
                }
            }
            Phase::Restore => {
                // No I²C here. Finish this small group before returning to
                // the key scanner or radio. A live command must never land
                // between the mode and its Favorite value.
                for (field, value) in self.fields.iter().zip(self.confirmed) {
                    if port.can_restore(field) && !port.restore(field.property(), value) {
                        self.phase = Phase::Held;
                        return false;
                    }
                }
                self.phase = Phase::Track;
                return true;
            }
            Phase::Track => {
                if let Some(value) = port.requested(field.property())
                    && value != *saved
                    && field.accepts(value)
                {
                    field.encode(value, bytes);
                    self.phase = Phase::Program(value);
                } else {
                    self.advance(Phase::Track);
                }
            }
            Phase::Program(value) => {
                self.phase = match port.program(field.address, bytes) {
                    Poll::Pending => return false,
                    Poll::Ready(true) => Phase::Confirm(value),
                    Poll::Ready(false) => Phase::Held,
                };
            }
            Phase::Held => {}
        }
        false
    }
}

#[cfg(test)]
mod tests;
