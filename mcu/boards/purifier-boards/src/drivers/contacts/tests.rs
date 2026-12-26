//! Host fixtures for contact latching, feedback and simultaneous EXTI vectors.
use super::*;

const MB3: Lines = Lines {
    fg: 1,
    door: 1 << 4,
    lid: 0,
    key: 1 << 7,
};
const MEB1: Lines = Lines {
    fg: 1 << 4,
    door: 1 << 5,
    lid: 0,
    key: 1 << 10,
};
const MB5: Lines = Lines {
    fg: 1,
    door: 1 << 4,
    lid: 1 << 2,
    key: 1 << 10,
};
const VB4: Lines = Lines {
    fg: 1 << 9,
    door: 1 << 4,
    lid: 1 << 5,
    key: 1 << 7,
};
const ZA1: Lines = Lines {
    fg: 1,
    door: 1 << 4,
    lid: 0,
    key: 1 << 7,
};

#[test]
fn short_open_is_consumed_once_and_level_persists() {
    for lines in [MB3, MEB1, MB5, VB4, ZA1] {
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

#[test]
fn touch_acknowledgement_preserves_door_and_feedback_for_their_vectors() {
    let events = Events::new();
    let snapshot = MB3.key | MB3.fg | MB3.door | (1 << 6);
    assert_eq!(MB3.pending(0x03e0, snapshot), MB3.key);
    events.record(MB3, MB3.pending(1, snapshot));
    assert!(!events.inhibited());
    events.record(MB3, MB3.pending(1 << 4, snapshot));
    assert!(events.inhibited());
    assert_eq!(events.take_pulses(), 1);
    assert_eq!(events.take_pulses(), 0);
    assert_eq!(events.contacts(false, false), 1);
}
