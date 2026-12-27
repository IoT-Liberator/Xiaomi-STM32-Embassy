//! Observe reports at the radio, independently of the GET and SET responses.
use super::{request, CA4, OK, POLL, ZA3, ZA4, ZA4_V13, ZA5, ZA5_V18};

#[test]
fn legacy_panel_changes_coalesce_and_stop_after_acknowledgement() {
    for board in [ZA3, ZA4, ZA4_V13] {
        let mut m = board.boot();
        request(&mut m, b"down set_led_b 1\r", OK);
        request(&mut m, b"down set_led_b 2\r", OK);
        request(&mut m, b"down none\r", b"props led_b 2\r");
        request(&mut m, b"down none\r", b"");
        m.advance(200, POLL);
        m.exchange(b"down none\r", b"");
    }
}

#[test]
fn lost_ack_and_late_ok_do_not_hide_a_return_to_the_initial_setting() {
    for board in [ZA5, ZA5_V18] {
        let mut m = board.boot();
        request(&mut m, b"down set_properties 3 1 true\r", b"result 3 1 0\r");
        request(&mut m, b"down none\r", b"properties_changed 3 1 true\r");
        m.advance(1000, POLL);
        m.exchange(b"ok\r", b"");
        m.exchange(b"down set_properties 3 1 false\r", b"result 3 1 0\r");
        request(&mut m, b"down none\r", b"properties_changed 3 1 false\r");
        // The radio may have received true but lost both corrections.
        for _ in 0..2 {
            m.advance(1000, POLL);
            m.exchange(b"down none\r", b"properties_changed 3 1 false\r");
        }
        request(&mut m, b"down none\r", b"");
    }
}

#[test]
fn a_new_measurement_while_awaiting_ok_is_still_reported() {
    let mut m = CA4.boot();
    m.sample(&[0x8093_6666, 0xa200, 0, 100, 435]);
    request(
        &mut m,
        b"down none\r",
        b"properties_changed 2 2 0 2 7 100 3 7 25.0 3 8 77.0 3 9 50 7 1 435\r",
    );
    m.sample(&[0x8093_6666, 0xa200, 0, 98, 420]);
    request(
        &mut m,
        b"down none\r",
        b"properties_changed 2 7 98 7 1 420\r",
    );
    m.advance(1000, POLL);
    m.exchange(b"down none\r", b"properties_changed 2 7 98 7 1 420\r");
    request(&mut m, b"down none\r", b"");
}

#[test]
fn legacy_corrections_survive_two_losses_and_a_second_panel_change() {
    for board in [ZA3, ZA4, ZA4_V13] {
        let mut m = board.boot();
        request(&mut m, b"down set_led_b 1\r", OK);
        request(&mut m, b"down none\r", b"props led_b 1\r");
        m.advance(1000, POLL);
        m.exchange(b"down set_led_b 0\r", OK);
        request(&mut m, b"down none\r", b"props led_b 0\r");
        m.advance(1000, POLL);
        m.exchange(b"down set_buzzer 1\r", OK);
        request(&mut m, b"down none\r", b"props buzzer 1 led_b 0\r");
        request(&mut m, b"down none\r", b"");
    }
}

#[test]
fn retry_does_not_forget_a_water_reading_that_temporarily_disappeared() {
    let mut m = CA4.boot();
    m.sample(&[0x8093_6666, 0xa200, 0, 100, 435]);
    request(
        &mut m,
        b"down none\r",
        b"properties_changed 2 2 0 2 7 100 3 7 25.0 3 8 77.0 3 9 50 7 1 435\r",
    );
    m.sample(&[0x8093_6666, 0xa200, 0, 98, 435]);
    request(&mut m, b"down none\r", b"properties_changed 2 7 98\r");
    m.advance(1000, POLL);
    m.sample(&[0x8093_6666, 0xa200, 0, u32::MAX, 435]);
    m.exchange(b"down none\r", b"");
    m.sample(&[0x8093_6666, 0xa200, 0, 100, 435]);
    for _ in 0..3 {
        m.advance(1000, POLL);
        m.exchange(b"down none\r", b"properties_changed 2 7 100\r");
    }
    request(&mut m, b"down none\r", b"");
}
