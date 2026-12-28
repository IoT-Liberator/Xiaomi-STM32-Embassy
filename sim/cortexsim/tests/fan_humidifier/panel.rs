//! The host supplies decoded gestures and an independent legacy stop level.
//! Verify its effect through the radio and through the independent decision word.
use super::{request, Machine, ZA5, ZA5_V18};

const PANEL: u32 = 0x74;
const SPEED: u32 = 1;
const SWING: u32 = 2;
const STOP: u32 = 3;

fn gesture(m: &mut Machine, event: u32) {
    m.write_input(PANEL, event);
    m.exchange(b"", b"");
    assert_eq!(m.output(PANEL), 0);
}

#[test]
fn za5_local_cycle_restores_percent_then_steps_gears_and_wraps() {
    for board in [ZA5_V18, ZA5] {
        let mut m = board.boot();
        gesture(&mut m, SWING);
        request(&mut m, board.dialect.read, board.dialect.off);
        request(
            &mut m,
            b"down set_properties 6 8 45 2 7 0 2 10 5\r",
            b"result 6 8 0 2 7 0 2 10 0\r",
        );
        gesture(&mut m, STOP);
        assert_eq!(m.output(0x28), 0);
        request(
            &mut m,
            b"down get_properties 2 10 2 1\r",
            b"result 2 10 0 0 2 1 0 false\r",
        );
        for (gear, percent) in [(2, 45), (3, 74), (4, 100), (1, 1), (2, 35)] {
            gesture(&mut m, SPEED);
            assert_eq!(m.output(0x28), 1);
            let line = format!("result 2 2 0 {gear} 6 8 0 {percent} 2 7 0 0\r");
            request(
                &mut m,
                b"down get_properties 2 2 6 8 2 7\r",
                line.as_bytes(),
            );
        }
        gesture(&mut m, SWING);
        request(&mut m, b"down get_properties 2 3\r", b"result 2 3 0 true\r");
        gesture(&mut m, SWING);
        request(
            &mut m,
            b"down get_properties 2 3\r",
            b"result 2 3 0 false\r",
        );
        m.reset();
        board.startup(&mut m);
        request(
            &mut m,
            b"down get_properties 2 1 6 8\r",
            b"result 2 1 0 false 6 8 0 35\r",
        );
    }
}

#[test]
fn za5_local_stop_remains_available_under_lock() {
    for board in [ZA5_V18, ZA5] {
        let mut m = board.boot();
        request(
            &mut m,
            b"down set_properties 6 8 45 3 1 true\r",
            b"result 6 8 0 3 1 0\r",
        );
        gesture(&mut m, SWING);
        gesture(&mut m, SPEED);
        request(
            &mut m,
            b"down get_properties 2 1 2 3 6 8\r",
            b"result 2 1 0 true 2 3 0 false 6 8 0 45\r",
        );
        gesture(&mut m, STOP);
        gesture(&mut m, SPEED);
        request(
            &mut m,
            b"down get_properties 2 1 3 1 6 8\r",
            b"result 2 1 0 false 3 1 0 true 6 8 0 45\r",
        );
    }
}

#[test]
fn za5_discards_pending_local_requests_on_fault_or_reset() {
    for board in [ZA5_V18, ZA5] {
        let mut m = board.boot();
        m.write_input(0x24, 1);
        gesture(&mut m, SPEED);
        assert_eq!(m.output(0x28), 6);
        m.write_input(0x24, 0);
        request(&mut m, board.dialect.read, board.dialect.off);
        m.write_input(PANEL, SPEED);
        m.reset();
        board.startup(&mut m);
        assert_eq!(m.output(PANEL), 0);
        request(&mut m, board.dialect.read, board.dialect.off);
    }
}

#[test]
fn za5_reports_a_local_change_and_retries_until_acknowledged() {
    for board in [ZA5_V18, ZA5] {
        let mut m = board.boot();
        gesture(&mut m, SPEED);
        let report = b"properties_changed 2 1 true\r";
        request(&mut m, b"down none\r", report);
        m.advance(1000, super::POLL);
        m.exchange(b"down none\r", report);
        request(&mut m, b"down none\r", b"");
        m.advance(200, super::POLL);
        m.exchange(
            b"down get_properties 2 1 2 2\r",
            b"result 2 1 0 true 2 2 0 1\r",
        );
    }
}

#[test]
fn legacy_panel_stop_respects_the_lock_and_preserves_the_speed() {
    use super::{OK, ZA3, ZA4, ZA4_V13};
    for board in [ZA3, ZA4_V13, ZA4] {
        let mut m = board.boot();
        request(&mut m, board.dialect.turn_on, OK);
        request(&mut m, b"down set_speed_level 42\r", OK);
        request(&mut m, b"down set_child_lock \"on\"\r", OK);
        gesture(&mut m, STOP);
        request(&mut m, board.dialect.read, board.dialect.on);
        request(&mut m, b"down set_child_lock \"off\"\r", OK);
        gesture(&mut m, STOP);
        request(
            &mut m,
            b"down get_prop \"power\",\"speed_level\"\r",
            b"result \"off\",42\r",
        );
        gesture(&mut m, STOP);
        request(&mut m, board.dialect.read, board.dialect.off);
    }
}

#[test]
fn the_first_gesture_after_reconnection_uses_the_retained_lock_and_speed() {
    for (board, on, lock) in [(ZA5_V18, false, true), (ZA5, true, false)] {
        for edited in [false, true] {
            let mut m = board.boot();
            request(
                &mut m,
                b"down set_properties 6 8 45 3 1 true\r",
                b"result 6 8 0 3 1 0\r",
            );
            m.write_input(0x40, 1);
            m.reset();
            board.startup(&mut m);
            if edited {
                request(&mut m, b"down set_properties 4 3 75\r", b"result 4 3 0\r");
            }
            m.write_input(0x40, 0);
            gesture(&mut m, SPEED);
            assert_eq!(m.output(0x28), u32::from(on));
            let expected = format!("result 2 1 0 {on} 3 1 0 {lock} 6 8 0 45\r");
            request(
                &mut m,
                b"down get_properties 2 1 3 1 6 8\r",
                expected.as_bytes(),
            );
            m.reset();
            board.startup(&mut m);
            let brightness = if edited { 75 } else { 100 };
            let expected = format!("result 2 1 0 false 4 3 0 {brightness}\r");
            request(
                &mut m,
                b"down get_properties 2 1 4 3\r",
                expected.as_bytes(),
            );
        }
    }
}

const LEGACY_STOP: u32 = 0x88;

fn stop_input(m: &mut Machine, level: u32) {
    m.write_input(LEGACY_STOP, level);
    m.exchange(b"", b"");
    assert_eq!(m.output(LEGACY_STOP), level);
}

#[test]
fn legacy_unlock_while_stop_is_asserted_cancels_the_request() {
    use super::{OK, ZA3, ZA4, ZA4_V13};
    for board in [ZA3, ZA4_V13, ZA4] {
        let p = board.dialect;
        let mut m = board.boot();
        request(&mut m, p.turn_on, OK);
        request(&mut m, b"down set_speed_level 42\r", OK);
        request(&mut m, b"down set_poweroff_time 30\r", OK);
        request(&mut m, b"down set_child_lock \"on\"\r", OK);
        stop_input(&mut m, 1);
        request(&mut m, p.read, p.on);
        assert_eq!(m.output(0x28), 1);

        // Only the lock changes. A second stop gesture would hide an edge-only implementation.
        request(&mut m, b"down set_child_lock \"off\"\r", OK);
        assert_eq!(m.output(0x28), 0);
        assert_eq!(m.output(LEGACY_STOP), 1);
        request(
            &mut m,
            b"down get_prop \"power\",\"speed_level\",\"poweroff_time\"\r",
            b"result \"off\",42,0\r",
        );
        request(&mut m, p.turn_on, OK);
        request(&mut m, p.read, p.off);
        stop_input(&mut m, 0);
        request(&mut m, p.read, p.off);
    }
}

#[test]
fn released_legacy_stop_cannot_replay_on_unlock_or_reset() {
    use super::{OK, ZA3, ZA4, ZA4_V13};
    for board in [ZA3, ZA4_V13, ZA4] {
        let p = board.dialect;
        let mut m = board.boot();
        request(&mut m, p.turn_on, OK);
        request(&mut m, b"down set_child_lock \"on\"\r", OK);
        stop_input(&mut m, 1);
        stop_input(&mut m, 0);
        request(&mut m, b"down set_child_lock \"off\"\r", OK);
        request(&mut m, p.read, p.on);
        stop_input(&mut m, u32::MAX);
        request(&mut m, p.read, p.on);
        stop_input(&mut m, 1);
        assert_eq!(m.output(0x28), 0);
        m.reset();
        board.startup(&mut m);
        assert_eq!(m.output(LEGACY_STOP), 0);
        request(&mut m, p.turn_on, OK);
        request(&mut m, p.read, p.on);
    }
}

#[test]
fn legacy_stop_input_does_not_apply_to_numeric_appliances() {
    for board in [super::CA4, ZA5_V18, ZA5] {
        let p = board.dialect;
        let mut m = board.boot();
        request(&mut m, p.turn_on, p.accepted);
        stop_input(&mut m, 1);
        request(&mut m, p.read, p.on);
    }
}
