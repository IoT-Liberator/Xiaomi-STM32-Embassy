//! Sparse preference and wear records observed on both 3C revisions and
//! the 4 Lite. The product selects the format. Only mapped fields are
//! read and verified. This codec never initializes or repairs a device.
//!
//! Power is deliberately absent. Start off without
//! altering the original bytes. When reverting to stock, mb4 can start
//! powered from its own saved request. Reverting does not guarantee Off.

mod filter;
use core::task::Poll;
use purifier_core::xmodem::crc;
use purifier_profiles::numeric::DIRECT_FAVORITE_RPM;
pub use purifier_profiles::storage::Preference;
use purifier_profiles::storage::{FilterRecord, PreferenceMap, SparseLayout};

/// EEPROM and controller operations performed by the same polled owner.
/// A pending transfer resumes on the next pass, without waiting on the bus.
pub trait Port {
    /// Offset of the second page within the filter record, if needed.
    const FILTER_SPLIT: Option<usize>;
    /// Random read with a two-byte word address, high byte first.
    fn read(&mut self, address: u16, bytes: &mut [u8]) -> Poll<bool>;
    /// One page write. Completion only indicates transfer to the EEPROM.
    fn program(&mut self, address: u16, bytes: &[u8]) -> Poll<bool>;
    /// Restore the independently verified counter, unless already reset.
    fn restore_filter(&mut self, seconds: u32);
    /// Return a checkpoint in weighted seconds, or None for unknown usage.
    fn filter_checkpoint(&mut self, saved: u32) -> Option<u32>;
    /// False only for a preference already owned by an accepted request.
    fn can_restore(&self, preference: Preference) -> bool;
    /// Restore one validated setting without consulting the radio map.
    fn restore(&mut self, preference: Preference, value: u16) -> bool;
    /// Read the latest accepted request, including changes made by the keys.
    fn requested(&self, preference: Preference) -> Option<u16>;
}

/// One validated preference in the board's sparse record map.
#[derive(Clone, Copy)]
struct Field {
    address: u16,
    preference: Preference,
    width: u8,
    min: u16,
    max: u16,
}

impl Field {
    const fn new(address: u16, preference: Preference, width: u8, min: u16, max: u16) -> Self {
        Self {
            address,
            preference,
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

// Offset, decoded setting, total record size, minimum and maximum.
// The sparse maps exclude the filter counters and all unidentified fields.
const CRC_RECORDS: &[Field] = &[
    Field::new(0x20, Preference::Buzzer, 3, 0, 1),
    Field::new(
        0x60,
        Preference::Brightness,
        3,
        0,
        purifier_core::EXTENDED_BRIGHTNESS_MAX as u16,
    ),
    Field::new(0xa0, Preference::Mode, 3, 0, 2),
    Field::new(
        0x100,
        Preference::FavoriteRpm,
        4,
        *DIRECT_FAVORITE_RPM.start() as u16,
        *DIRECT_FAVORITE_RPM.end() as u16,
    ),
];
const BYTE_CELLS: &[Field] = &[
    Field::new(0x0b, Preference::Mode, 1, 0, 2),
    Field::new(0x0c, Preference::Buzzer, 1, 0, 1),
    Field::new(
        0x11,
        Preference::Brightness,
        1,
        0,
        purifier_core::BRIGHTNESS_MAX as u16,
    ),
    Field::new(0x12, Preference::FavoriteLevel, 1, 0, 14),
    Field::new(0x15, Preference::ChildLock, 1, 0, 1),
    Field::new(0x18, Preference::TemperatureUnit, 1, 1, 2),
];

/// Largest transfer payload, including any checksum.
pub const MAX_RECORD_BYTES: usize = 6;

/// End of the addressed record range, exclusive. It describes the codec's
/// address window, independently of the size of the physical EEPROM.
pub const fn addressed_end(layout: SparseLayout) -> usize {
    let mut end = filter::addressed_end(layout.filter);
    let fields = Records::new(layout).fields;
    let mut index = 0;
    while index < fields.len() {
        let field = fields[index];
        let field_end = field.address as usize + field.width as usize;
        if field_end > end {
            end = field_end;
        }
        index += 1;
    }
    end
}

/// Check sparse accesses at build time. For an unidentified part divide
/// writes on 8-byte boundaries to cover the 8/16/32-byte page hypotheses.
pub const fn filter_split(layout: SparseLayout, memory: drv_ee24::SerialMemory) -> Option<usize> {
    assert!(
        memory.address_bytes == 2,
        "sparse EEPROM requires two address bytes"
    );
    if let Some(size) = memory.capacity {
        assert!(
            addressed_end(layout) <= size,
            "sparse records exceed EEPROM capacity"
        );
    }
    let page = match memory.page_bytes {
        Some(n) => n,
        None => 8,
    };
    assert!(
        page.is_power_of_two() && page >= MAX_RECORD_BYTES,
        "unsupported sparse EEPROM page"
    );
    let fields = Records::new(layout).fields;
    let mut i = 0;
    while i < fields.len() {
        let field = fields[i];
        assert!(
            (field.address as usize % page) + field.width as usize <= page,
            "preference must be programmable in one page"
        );
        i += 1;
    }
    let start = filter::offset(layout.filter) as usize;
    let room = page - start % page;
    if start + room < filter::addressed_end(layout.filter) {
        Some(room)
    } else {
        None
    }
}

// A carry across the page boundary changes both halves of a seconds
// counter. Either write order alone can turn an interrupted checkpoint
// into a different, plausible age. A high byte of FE is outside the
// 1000-day reporting range and distinct from an erased high byte (FF).
// Use only the counter itself. This guards the intervals *between*
// completed page writes, not power failure inside a programming cycle.
const INCOMPLETE: u8 = 0xfe;

#[derive(Clone, Copy)]
enum Carry {
    Mark,
    CheckMark,
    WriteLow,
    CheckLow,
}

#[derive(Clone, Copy)]
enum Phase {
    ReadFilter,
    VerifyFilter,
    Carry(Carry),
    WriteFilter { tail: bool },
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
    confirmed: [u16; BYTE_CELLS.len()],
    bytes: [u8; MAX_RECORD_BYTES],
    filter: FilterRecord,
    filter_seconds: Option<u32>,
    preferences: bool,
    invalid: bool,
    cursor: usize,
    phase: Phase,
}

impl Records {
    /// The board selects settings and counter formats independently.
    pub const fn new(layout: SparseLayout) -> Self {
        Self {
            fields: match layout.preferences {
                PreferenceMap::CrcRecords => CRC_RECORDS,
                PreferenceMap::ByteCells => BYTE_CELLS,
            },
            confirmed: [0; BYTE_CELLS.len()],
            bytes: [0; MAX_RECORD_BYTES],
            filter: layout.filter,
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

    /// True on invalid preferences, an incomplete seconds checkpoint,
    /// a bus fault or a failed readback.
    /// A valid but superseded boot snapshot is not a storage fault.
    pub fn faulted(&self) -> bool {
        self.invalid || matches!(self.phase, Phase::Held)
    }

    /// The verified boot settings are applied, or startup reached a terminal
    /// fault and the caller can continue with its live settings.
    pub fn startup_resolved(&self) -> bool {
        match self.phase {
            Phase::ReadFilter
            | Phase::VerifyFilter
            | Phase::Load
            | Phase::Verify
            | Phase::Restore => false,
            Phase::Track
            | Phase::Program(_)
            | Phase::Confirm(_)
            | Phase::Carry(_)
            | Phase::WriteFilter { .. }
            | Phase::ConfirmFilter
            | Phase::Held => true,
        }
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

    // Verify the guard before wrapping the low bytes, then verify both
    // pages before replacing the guard with the actual high byte.
    fn carry_step(&mut self, port: &mut impl Port, step: Carry) {
        let (address, bytes) = filter::record(self.filter, &mut self.bytes);
        let (result, next) = match step {
            Carry::Mark => (
                port.program(address + 3, &[INCOMPLETE]),
                Phase::Carry(Carry::CheckMark),
            ),
            Carry::CheckMark => (
                port.read(address + 3, &mut bytes[3..])
                    .map(|ok| ok && bytes[3] == INCOMPLETE),
                Phase::Carry(Carry::WriteLow),
            ),
            Carry::WriteLow => (
                port.program(address, &bytes[..3]),
                Phase::Carry(Carry::CheckLow),
            ),
            Carry::CheckLow => {
                let Poll::Ready(ok) = port.read(address, bytes) else {
                    return;
                };
                let Some(target) = self.filter_seconds.map(u32::to_le_bytes) else {
                    self.phase = Phase::Held;
                    return;
                };
                let verified = ok && bytes[3] == INCOMPLETE && bytes[..3] == target[..3];
                bytes[3] = target[3];
                (Poll::Ready(verified), Phase::WriteFilter { tail: true })
            }
        };
        self.phase = match result {
            Poll::Pending => return,
            Poll::Ready(true) => next,
            Poll::Ready(false) => Phase::Held,
        };
    }

    fn filter_step<P: Port>(&mut self, port: &mut P) {
        let (address, bytes) = filter::record(self.filter, &mut self.bytes);
        if let Phase::WriteFilter { tail } = self.phase {
            // Keep the encoded record immutable across both programming
            // intervals. Confirm the whole record in one random read.
            let (start, data, next) = match P::FILTER_SPLIT {
                Some(at) if !tail => (address, &bytes[..at], Phase::WriteFilter { tail: true }),
                Some(at) => (address + at as u16, &bytes[at..], Phase::ConfirmFilter),
                None => (address, &bytes[..], Phase::ConfirmFilter),
            };
            self.phase = match port.program(start, data) {
                Poll::Pending => return,
                Poll::Ready(true) => next,
                Poll::Ready(false) => Phase::Held,
            };
            return;
        }
        let Poll::Ready(ok) = port.read(address, bytes) else {
            return;
        };
        let seconds = filter::decode(self.filter, bytes);
        if !ok {
            self.phase = Phase::Held;
        } else if matches!(self.phase, Phase::ReadFilter) {
            self.filter_seconds = seconds;
            self.phase = Phase::VerifyFilter;
        } else if matches!(self.phase, Phase::VerifyFilter) {
            if seconds != self.filter_seconds {
                self.filter_seconds = None;
            } else if self.filter == FilterRecord::Seconds && bytes[3] == INCOMPLETE {
                // Leave usage unknown. A matching pair of reads permits
                // an explicit reset, never a repair inferred from the low bytes.
                self.invalid = true;
            } else if let Some(value) = seconds {
                port.restore_filter(value);
            }
            self.phase = Phase::Load;
        } else if seconds == self.filter_seconds {
            self.invalid = !self.preferences;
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
    pub fn step<P: Port>(&mut self, port: &mut P) -> bool {
        if matches!(self.phase, Phase::Track) && self.cursor == 0 {
            if let Some(saved) = self.filter_seconds
                && let Some(next) = port.filter_checkpoint(saved)
                && next != saved
            {
                let (_, bytes) = filter::record(self.filter, &mut self.bytes);
                filter::encode(self.filter, next, bytes);
                self.filter_seconds = filter::decode(self.filter, bytes);
                self.phase = if P::FILTER_SPLIT == Some(3)
                    && self.filter == FilterRecord::Seconds
                    && next >> 24 > saved >> 24
                {
                    Phase::Carry(Carry::Mark)
                } else {
                    Phase::WriteFilter { tail: false }
                };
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
            Phase::Carry(step) => self.carry_step(port, step),
            Phase::ReadFilter
            | Phase::VerifyFilter
            | Phase::WriteFilter { .. }
            | Phase::ConfirmFilter => self.filter_step(port),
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
                    if port.can_restore(field.preference) && !port.restore(field.preference, value)
                    {
                        self.phase = Phase::Held;
                        return false;
                    }
                }
                self.phase = Phase::Track;
                return true;
            }
            Phase::Track => {
                if let Some(value) = port.requested(field.preference)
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
