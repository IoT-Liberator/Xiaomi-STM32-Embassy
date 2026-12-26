//! EXTI masks for the pin assignments in meb1.rs, mb5.rs, vb4.rs and za1.rs.
//! The corresponding handlers live in ports/interrupts.rs. 3H handles
//! edges separately in mb3/contacts.rs.
//! Decode a snapshot before clearing it so PA5, PB7 and PB9
//! can all be pending on the Pro's EXTI9_5 vector without losing an event.
use core::sync::atomic::{AtomicU8, AtomicU32, Ordering::Relaxed};

#[derive(Clone, Copy)]
pub(crate) struct Lines {
    pub(crate) fg: u32,
    pub(crate) door: u32,
    pub(crate) lid: u32,
    pub(crate) key: u32,
}

#[cfg(any(test, feature = "meb1"))]
pub(crate) const MEB1: Lines = Lines {
    fg: 1 << 4,
    door: 1 << 5,
    lid: 0,
    key: 1 << 10,
};
#[cfg(any(test, feature = "mb5"))]
pub(crate) const MB5: Lines = Lines {
    fg: 1,
    door: 1 << 4,
    lid: 1 << 2,
    key: 1 << 10,
};
#[cfg(any(test, feature = "vb4"))]
pub(crate) const VB4: Lines = Lines {
    fg: 1 << 9,
    door: 1 << 4,
    lid: 1 << 5,
    key: 1 << 7,
};
#[cfg(any(test, feature = "za1"))]
pub(crate) const ZA1: Lines = Lines {
    fg: 1,
    door: 1 << 4,
    lid: 0,
    key: 1 << 7,
};

pub(crate) struct Events {
    pulses: AtomicU32,
    contacts: AtomicU8,
    key: AtomicU8,
}

impl Events {
    pub(crate) const fn new() -> Self {
        Self {
            pulses: AtomicU32::new(0),
            contacts: AtomicU8::new(0),
            key: AtomicU8::new(0),
        }
    }

    pub(crate) fn record(&self, lines: Lines, pending: u32) {
        if pending & lines.fg != 0 {
            self.pulses.fetch_add(1, Relaxed);
        }
        let open = u8::from(pending & lines.door != 0) | (u8::from(pending & lines.lid != 0) << 1);
        if open != 0 {
            self.contacts.fetch_or(open, Relaxed);
        }
        if pending & lines.key != 0 {
            self.key.store(1, Relaxed);
        }
    }

    pub(crate) fn pulses(&self) -> u32 {
        self.pulses.load(Relaxed)
    }

    pub(crate) fn inhibited(&self) -> bool {
        self.contacts.load(Relaxed) != 0
    }

    pub(crate) fn contacts(&self, door: bool, lid: bool) -> u8 {
        self.contacts.swap(0, Relaxed) | u8::from(door) | (u8::from(lid) << 1)
    }

    pub(crate) fn keys(&self, down: [bool; 3]) -> u8 {
        self.key.swap(0, Relaxed)
            | u8::from(down[0])
            | (u8::from(down[1]) << 1)
            | (u8::from(down[2]) << 2)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn short_open_is_consumed_once_and_level_persists() {
        for lines in [MEB1, MB5, VB4, ZA1] {
            let e = Events::new();
            e.record(lines, lines.door);
            assert!(e.inhibited());
            assert_eq!(e.contacts(false, false), 1);
            assert_eq!(e.contacts(false, false), 0);
            e.record(lines, lines.lid);
            assert_eq!(e.contacts(true, false), if lines.lid == 0 { 1 } else { 3 });
            assert_eq!(e.contacts(true, false), 1);
            assert_eq!(e.pulses(), 0);
        }
    }

    #[test]
    fn pro_shared_vector_preserves_simultaneous_inputs() {
        let e = Events::new();
        e.record(VB4, (1 << 9) | (1 << 7) | (1 << 5));
        assert_eq!(e.pulses(), 1);
        assert_eq!(e.keys([false, false, true]), 5);
        assert_eq!(e.keys([false; 3]), 0);
        assert_eq!(e.contacts(false, false), 2);
        e.record(VB4, 1 << 7);
        assert_eq!(e.pulses(), 1);
        e.record(VB4, 1 << 9);
        assert_eq!(e.pulses(), 2);
    }
}
