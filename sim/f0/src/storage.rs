//! Synthetic nonvolatile store for power-cut scenarios. The runner retains
//! two slots across reset. These offsets are inside the simulator mailbox,
//! never addresses on an appliance EEPROM. A header is committed last.
use crate::registers::{MAILBOX, read, write};
use fan::Fan;
use humidifier::Humidifier;
use smartmi_link::Revision;

const FAILURE: u32 = MAILBOX + 0x40;
const STATUS: u32 = MAILBOX + 0x44;
const A: u32 = MAILBOX + 0x50;
const B: u32 = MAILBOX + 0x60;
const FORMAT: u32 = 0x5301_0000;

pub trait Settings: Clone {
    fn snapshot(&self) -> [u8; 8];
    fn merge(&mut self, saved: &Self, touched: u8);
    fn running_lock(&self) -> u8 {
        0
    }
    fn restore(&mut self, revision: Revision, bytes: [u8; 8]) -> bool;
}

impl Settings for Fan {
    fn running_lock(&self) -> u8 {
        self.running_lock_mask()
    }

    fn merge(&mut self, saved: &Self, touched: u8) {
        self.restore_untouched(saved, touched);
    }

    fn snapshot(&self) -> [u8; 8] {
        self.settings()
    }

    fn restore(&mut self, revision: Revision, bytes: [u8; 8]) -> bool {
        self.restore_settings_for(revision, bytes)
    }
}

impl Settings for Humidifier {
    fn merge(&mut self, saved: &Self, touched: u8) {
        self.restore_untouched(saved, touched);
    }

    fn snapshot(&self) -> [u8; 8] {
        self.settings()
    }

    fn restore(&mut self, _: Revision, bytes: [u8; 8]) -> bool {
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

pub struct Store {
    tag: u32,
    active: Option<Record>,
    defaults: [u8; 8],
    disconnected: bool,
    pending: u8,
    running_lock: u8,
    revision: Revision,
}

impl Store {
    pub fn load(revision: Revision, unit: &mut impl Settings) -> Self {
        // The selector includes the reference revision. Replaying a different
        // model with the same simulated storage cannot cross-load settings.
        let tag = FORMAT | (read(MAILBOX) << 8);
        let defaults = unit.snapshot();
        let mut active = None;
        let disconnected = read(FAILURE) == 1;
        if disconnected {
            write(STATUS, 1); // device absent
        } else {
            let mut candidates = [Record::read(A, tag), Record::read(B, tag)];
            if let [Some(a), Some(b)] = &candidates
                && b.sequence == a.sequence.wrapping_add(1)
            {
                candidates.swap(0, 1);
            }
            write(STATUS, 0); // erased or invalid, keep cold defaults
            for record in candidates.into_iter().flatten() {
                if unit.restore(revision, record.settings) {
                    active = Some(record);
                    write(STATUS, 2);
                    break;
                }
            }
        }
        Self {
            tag,
            active,
            defaults,
            disconnected,
            pending: 0,
            running_lock: unit.running_lock(),
            revision,
        }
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
            if !self.disconnected || self.pending == 0 || read(FAILURE) == 1 {
                return;
            }
        }

        let failure = read(FAILURE);
        if failure == 1 {
            self.disconnected = true;
            write(STATUS, 1);
            return;
        }
        if self.disconnected {
            self.reconnect(unit);
        }
        if self.pending != 0 {
            self.save(unit.snapshot(), failure);
        }
    }

    fn reconnect(&mut self, unit: &mut impl Settings) {
        // Validate both slots before choosing the next one to overwrite.
        // Only a missing cold start needs to import preferences. A running
        // session already has them, including any live buzzer value.
        let mut saved = unit.clone();
        let recovered = Self::load(self.revision, &mut saved);
        if self.active.is_none() && recovered.active.is_some() {
            unit.merge(&saved, self.pending);
            self.running_lock = unit.running_lock();
        }
        self.active = recovered.active;
        self.disconnected = false;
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
