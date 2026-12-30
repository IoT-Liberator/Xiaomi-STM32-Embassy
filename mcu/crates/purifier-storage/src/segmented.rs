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
use purifier_core::xmodem::crc;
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
    /// False if a live request took ownership during the boot reads.
    fn can_restore(&self) -> bool;
    /// Restore one validated setting through the controller's numeric API.
    fn restore(&mut self, property: (u16, u16), value: u16) -> bool;
    /// Read the latest accepted request, including changes made by the keys.
    fn requested(&self, property: (u16, u16)) -> Option<u16>;
}

#[derive(Clone, Copy)]
struct Field {
    address: u16,
    property: (u16, u16),
    width: usize,
    min: u16,
    max: u16,
}

impl Field {
    const fn new(address: u16, property: (u16, u16), width: usize, min: u16, max: u16) -> Self {
        Self {
            address,
            property,
            width,
            min,
            max,
        }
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
        (bytes.len() == self.width && self.accepts(value)).then_some(value)
    }

    fn encode(self, value: u16, bytes: &mut [u8]) {
        if self.width == 1 {
            bytes[0] = value as u8;
        } else {
            let (payload, checksum) = bytes.split_at_mut(self.width - 2);
            payload.copy_from_slice(&value.to_le_bytes()[..payload.len()]);
            checksum.copy_from_slice(&crc(payload).to_le_bytes());
        }
    }
}

// Offset, numeric property, total record size, minimum and maximum.
// The sparse maps exclude the filter counters and all unidentified fields.
const DIRECT_RPM: &[Field] = &[
    Field::new(0x20, (6, 1), 3, 0, 1), // buzzer
    Field::new(0x60, (7, 2), 3, 0, 8), // brightness
    Field::new(0xa0, (2, 4), 3, 0, 2), // mode
    Field::new(
        0x100,
        (9, 3),
        4,
        *DIRECT_FAVORITE_RPM.start() as u16,
        *DIRECT_FAVORITE_RPM.end() as u16,
    ),
];
const INDEXED: &[Field] = &[
    Field::new(0x0b, (2, 4), 1, 0, 2),   // mode
    Field::new(0x0c, (6, 1), 1, 0, 1),   // buzzer
    Field::new(0x11, (13, 2), 1, 0, 2),  // brightness
    Field::new(0x12, (9, 11), 1, 0, 14), // Favorite level
    Field::new(0x15, (8, 1), 1, 0, 1),   // child lock
    Field::new(0x18, (14, 1), 1, 1, 2),  // temperature unit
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
    fields: &'static [Field],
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

    // A transfer failure stops all writes. An invalid preference, or a
    // request during boot, leaves independent filter accounting available.
    fn skip_preferences(&mut self, invalid: bool) {
        self.invalid = invalid;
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
    /// Returns true only on restoration, so the caller can establish
    /// the initial report baseline without announcing restored values.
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
        let bytes = &mut self.bytes[..field.width];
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
                        self.skip_preferences(true);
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
                    Phase::Verify => self.skip_preferences(true),
                    _ => self.phase = Phase::Held,
                }
            }
            Phase::Restore => {
                if !port.can_restore() {
                    self.skip_preferences(false);
                    return false;
                }
                // No I²C here. Finish this small group before returning to
                // the key scanner or radio. A live command must never land
                // between the mode and its Favorite value.
                for (field, value) in self.fields.iter().zip(self.confirmed) {
                    if !port.restore(field.property, value) {
                        self.phase = Phase::Held;
                        return false;
                    }
                }
                self.phase = Phase::Track;
                return true;
            }
            Phase::Track => {
                if let Some(value) = port.requested(field.property)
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
