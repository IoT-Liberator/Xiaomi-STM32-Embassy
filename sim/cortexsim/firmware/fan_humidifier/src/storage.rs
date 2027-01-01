//! Synthetic nonvolatile store for power-cut scenarios. The runner retains
//! two slots across reset. These offsets are inside the simulator mailbox,
//! never addresses on an appliance EEPROM. A header is committed last.
use crate::registers::{MAILBOX, read, write};
use fan::Fan;
use humidifier::Humidifier;
use smartmi_link::Reference;

const FAILURE: u32 = MAILBOX + 0x40;
const STATUS: u32 = MAILBOX + 0x44;
const A: u32 = MAILBOX + 0x50;
const B: u32 = MAILBOX + 0x60;
const FORMAT: u32 = 0x5301_0000;

pub trait Settings: Clone {
    fn start_without_storage(&mut self) {}
    fn snapshot(&self) -> [u8; 8];
    fn merge(&mut self, saved: &Self, touched: u8);
    fn running_lock(&self) -> u8 {
        0
    }
    fn restore(&mut self, reference: Reference, bytes: [u8; 8]) -> bool;
}

impl Settings for Fan {
    fn start_without_storage(&mut self) {
        Fan::start_without_storage(self);
    }

    fn running_lock(&self) -> u8 {
        self.running_lock_mask()
    }

    fn merge(&mut self, saved: &Self, touched: u8) {
        self.restore_untouched(saved, touched);
    }

    fn snapshot(&self) -> [u8; 8] {
        self.settings()
    }

    fn restore(&mut self, reference: Reference, bytes: [u8; 8]) -> bool {
        self.restore_settings_for(reference, bytes)
    }
}

impl Settings for Humidifier {
    fn merge(&mut self, saved: &Self, touched: u8) {
        self.restore_untouched(saved, touched);
    }

    fn snapshot(&self) -> [u8; 8] {
        self.settings()
    }

    fn restore(&mut self, _: Reference, bytes: [u8; 8]) -> bool {
        self.restore_settings(bytes)
    }
}

struct Record {
    at: u32,
    sequence: u8,
    settings: [u8; 8],
}

impl Record {
    fn read(at: u32, tag: u32) -> Option<Self> {
        let header = read(at);
        if header & !0xff != tag {
            return None;
        }
        let mut settings = [0; 8];
        settings[..4].copy_from_slice(&read(at + 4).to_le_bytes());
        settings[4..].copy_from_slice(&read(at + 8).to_le_bytes());
        (read(at + 12) == checksum(header, &settings)).then_some(Self {
            at,
            sequence: header as u8,
            settings,
        })
    }
}

fn checksum(header: u32, data: &[u8; 8]) -> u32 {
    let mut crc = slot_image::Crc::new();
    crc.update(&header.to_le_bytes());
    crc.update(data);
    crc.finish()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Connection {
    Online,
    AbsentAtBoot,
    Detached,
}

pub struct Store {
    tag: u32,
    active: Option<Record>,
    defaults: [u8; 8],
    connection: Connection,
    pending: u8,
    running_lock: u8,
    reference: Reference,
}

impl Store {
    pub fn load(reference: Reference, unit: &mut impl Settings) -> Self {
        // The selector includes the reference revision. Replaying a different
        // model with the same simulated storage cannot cross-load settings.
        let tag = FORMAT | (read(MAILBOX) << 8);
        let defaults = unit.snapshot();
        let (active, connection) = if read(FAILURE) == 1 {
            unit.start_without_storage();
            write(STATUS, 1);
            (None, Connection::AbsentAtBoot)
        } else {
            (Self::read_latest(tag, reference, unit), Connection::Online)
        };
        Self {
            tag,
            active,
            defaults,
            connection,
            pending: 0,
            running_lock: unit.running_lock(),
            reference,
        }
    }

    fn read_latest(tag: u32, reference: Reference, unit: &mut impl Settings) -> Option<Record> {
        let mut candidates = [Record::read(A, tag), Record::read(B, tag)];
        if let [Some(a), Some(b)] = &candidates
            && b.sequence == a.sequence.wrapping_add(1)
        {
            candidates.swap(0, 1);
        }
        for record in candidates.into_iter().flatten() {
            if unit.restore(reference, record.settings) {
                write(STATUS, 2);
                return Some(record);
            }
        }
        write(STATUS, 0); // erased or invalid
        None
    }

    /// Some(0) is an accepted volatile write. None means there was no
    /// successful SET. Reading defaults is never an instruction to save them.
    pub fn observe(&mut self, unit: &mut impl Settings, accepted: Option<u8>) {
        let lock = unit.running_lock();
        let changed = self.running_lock ^ lock;
        self.running_lock = lock;
        self.pending |= accepted.unwrap_or(0) | changed;
        if accepted.is_none() && changed == 0 {
            // Complete preferences explicitly queued during an outage once
            // the device returns. A torn commit is not a reconnect.
            if self.connection == Connection::Online || self.pending == 0 || read(FAILURE) == 1 {
                return;
            }
        }

        self.sync(unit);
    }

    /// A gesture depends on the lock and active preset. At a cold reconnect
    /// recover both before deciding whether the action is allowed. Flush
    /// earlier edits even if the recovered lock rejects this gesture.
    pub fn before_panel(&mut self, unit: &mut impl Settings) {
        if self.connection == Connection::AbsentAtBoot {
            self.sync(unit);
        }
    }

    fn sync(&mut self, unit: &mut impl Settings) {
        let failure = read(FAILURE);
        if failure == 1 {
            if self.connection == Connection::Online {
                self.connection = Connection::Detached;
            }
            write(STATUS, 1);
            return;
        }
        if self.connection != Connection::Online {
            self.reconnect(unit);
        }
        if self.pending != 0 {
            self.save(unit.snapshot(), failure);
        }
    }

    fn reconnect(&mut self, unit: &mut impl Settings) {
        // Validate both slots before choosing the next one to overwrite.
        // Even a blank device may have been attached to a live session.
        // Import cold preferences only if the initial read never happened.
        let mut saved = unit.clone();
        self.active = Self::read_latest(self.tag, self.reference, &mut saved);
        // Keep the erased defaults captured before applying any fallback.
        if self.connection == Connection::AbsentAtBoot
            && (self.active.is_some() || saved.restore(self.reference, self.defaults))
        {
            unit.merge(&saved, self.pending);
            self.running_lock = unit.running_lock();
        }
        self.connection = Connection::Online;
    }

    fn save(&mut self, mut settings: [u8; 8], failure: u32) {
        // A cold start may normalize an encoded preference, e.g. the legacy
        // buzzer. Preserve its original byte until that field is edited.
        // A blank device already boots at defaults. Power and timers alone
        // must not create a record just to encode an unchanged lock byte.
        let original = self.active.as_ref().map_or(self.defaults, |r| r.settings);
        for (index, byte) in settings.iter_mut().enumerate() {
            if self.pending & (1 << index) == 0 {
                *byte = original[index];
            }
        }
        if settings == original {
            self.pending = 0;
            return;
        }
        let (at, sequence) = match &self.active {
            Some(active) => (
                if active.at == A { B } else { A },
                active.sequence.wrapping_add(1),
            ),
            None => (A, 1),
        };
        let header = self.tag | u32::from(sequence);
        let words = [
            0, // invalidate the older slot first
            u32::from_le_bytes(settings[..4].try_into().unwrap()),
            u32::from_le_bytes(settings[4..].try_into().unwrap()),
            checksum(header, &settings),
            header,
        ];
        for (step, word) in words.into_iter().enumerate() {
            if failure == step as u32 + 2 {
                write(STATUS, 3); // interrupted before this word
                return;
            }
            let offset = (step as u32 % 4) * 4;
            write(at + offset, word);
        }
        self.active = Some(Record {
            at,
            sequence,
            settings,
        });
        self.pending = 0;
        write(STATUS, 4);
    }
}
