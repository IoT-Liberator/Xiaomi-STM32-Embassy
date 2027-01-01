//! Smartmi's independent gesture receiver. Inject the five-byte serial
//! frames, including invalid checks and interrupted sequences.

use crate::harness::unit::{MiioLink, Unit};

fn ready() -> Unit {
    let mut u = Unit::new(Default::default());
    u.on();
    u.change(15, 13, "true");
    u.change(2, 5, "0");
    u
}

fn inject(u: &mut Unit, bytes: &[u8]) {
    u.transfer().gesture(bytes);
    u.run(120);
}

fn gesture(u: &mut Unit, id: u8) {
    let check = [0xbf, 0x92, 0x66, 0xc8, 0x3c][usize::from(id - 1)];
    inject(u, &[0x1a, 0, id, 0, check]);
}

pub fn serial_gestures_need_complete_frames_and_resynchronize() {
    let mut u = ready();
    inject(&mut u, &[0x1a, 0, 3, 0, 0x67]);
    inject(&mut u, &[0x1a, 0, 3]);
    assert_eq!(u.get(2, 5), "0");
    gesture(&mut u, 3);
    assert_eq!(u.get(2, 5), "1");
    gesture(&mut u, 4);
    assert_eq!(u.get(2, 5), "0");
    gesture(&mut u, 4);
    assert_eq!(u.get(2, 5), "2");
    gesture(&mut u, 3);
    assert_eq!(u.get(2, 5), "0");
}

pub fn disabled_or_locked_gestures_do_not_change_settings() {
    let mut u = ready();
    u.change(15, 13, "false");
    gesture(&mut u, 3);
    assert_eq!(u.get(2, 5), "0");
    u.change(15, 13, "true");
    u.change(7, 1, "true");
    gesture(&mut u, 4);
    assert_eq!(u.get(2, 5), "0");
    u.change(7, 1, "false");
    gesture(&mut u, 3);
    assert_eq!(u.get(2, 5), "1");
}

pub fn stopping_by_gesture_needs_eight_consecutive_valid_ids() {
    let mut u = ready();
    for reset in [1, 2, 3, 4, 0] {
        for _ in 0..7 {
            gesture(&mut u, 5);
        }
        assert_eq!(u.get(2, 1), "true", "stopped before the eighth frame");
        if reset == 0 {
            u.change(15, 13, "false");
            u.run(300);
            u.change(15, 13, "true");
        } else {
            gesture(&mut u, reset);
        }
    }
    for _ in 0..7 {
        gesture(&mut u, 5);
    }
    assert_eq!(u.get(2, 1), "true");
    gesture(&mut u, 5);
    u.run(500);
    assert_eq!(u.get(2, 1), "false");
    assert_eq!(u.clock(), 0);
    gesture(&mut u, 3);
    assert_eq!(u.get(2, 1), "false", "a gesture woke the unit");
}
