//! Exercise requested state and simulated stops independently of the wire ACK.
use super::{request, ALL, CA4, NUMERIC};

#[test]
fn an_external_trip_cancels_pending_power_until_a_fresh_request() {
    for board in ALL {
        let p = board.dialect;
        let mut m = board.boot();
        request(&mut m, p.turn_on, p.accepted);
        request(&mut m, p.read, p.on);
        m.write_input(0x24, 1);
        m.exchange(b"", b"");
        assert_eq!(m.output(0x28), 6);
        request(&mut m, p.read, p.off);
        request(&mut m, p.turn_on, p.accepted);
        m.write_input(0x24, 0);
        request(&mut m, p.read, p.off);
        assert_eq!(m.output(0x28), 0);
        request(&mut m, p.turn_on, p.accepted);
        request(&mut m, p.read, p.on);
    }
}

#[test]
fn ca4_distinguishes_humidity_hold_dry_tank_and_missing_feedback() {
    let mut m = CA4.boot();
    request(&mut m, NUMERIC.turn_on, NUMERIC.accepted);
    assert_eq!(m.output(0x28), 2);
    // Two adjacent raw humidity readings straddle the 70% startup target.
    // The sensor adapter truncates to whole percentages.
    let read = b"down get_properties 3 9 2 6\r";
    m.sample(&[0xb393_6666, 0xab33, 0, 100, 0]);
    request(&mut m, read, b"result 3 9 0 70 2 6 0 70\r");
    assert_eq!(m.output(0x28), 5);
    m.sample(&[0xb393_6666, 0x9a32, 0, 100, 0]);
    request(&mut m, read, b"result 3 9 0 69 2 6 0 70\r");
    assert_eq!(m.output(0x28), 1);

    // Keep the 50% RH sample fixed while changing only the target.
    m.sample(&[0x8093_6666, 0xa200, 0, 100, 0]);
    assert_eq!(m.output(0x28), 1);
    request(&mut m, b"down set_properties 2 6 50\r", b"result 2 6 0\r");
    assert_eq!(m.output(0x28), 5);
    request(&mut m, b"down set_properties 2 6 51\r", b"result 2 6 0\r");
    assert_eq!(m.output(0x28), 1);
    m.sample(&[0x8093_6666, 0xa200, 0, 0, 0]);
    assert_eq!(m.output(0x28), 4);
    request(
        &mut m,
        b"down set_properties 2 5 1\r",
        b"result 2 5 -4002\r",
    );
    m.sample(&[0x8093_6666, 0xa200, 1, 0, 0]);
    assert_eq!(m.output(0x28), 3);
    m.sample(&[0x8093_6666, 0xa300, 0, 20, 0]); // bad humidity CRC
    assert_eq!(m.output(0x28), 2);
    m.sample(&[0x8093_6666, 0xa200, 0, 20, 0]);
    assert_eq!(m.output(0x28), 1);
    m.reset();
    CA4.startup(&mut m);
    assert_eq!(m.output(0x28), 0);
}

#[test]
fn extra_ca4_fields_are_observations_only() {
    let mut m = CA4.boot();
    m.write_input(0x30, 1);
    m.write_input(0x34, 0);
    m.write_input(0x38, 0);
    m.write_input(0x3c, 200);
    m.sample(&[0x8093_6666, 0xa200, 0, 0, 0]);
    request(
        &mut m,
        b"down set_properties 2 11 300\r",
        b"result 2 11 -4002\r",
    );
    request(
        &mut m,
        b"down get_properties 2 9 2 10 2 11 2 1\r",
        b"result 2 9 0 0 2 10 0 0 2 11 0 200 2 1 0 false\r",
    );
}

#[test]
fn ca4_auxiliary_values_are_one_shot_full_width_and_discarded_on_reset() {
    let mut m = CA4.boot();
    for (raw, expected) in [
        (201, "result 2 11 0 201\r"),
        (65_536, "result 2 11 -4004\r"),
    ] {
        m.write_input(0x30, 1);
        m.write_input(0x3c, raw);
        m.sample(&[0x8093_6666, 0xa200, 0, 0, 0]);
        request(&mut m, b"down get_properties 2 11\r", expected.as_bytes());
        m.sample(&[0x8093_6666, 0xa200, 0, 0, 0]);
        request(
            &mut m,
            b"down get_properties 2 11\r",
            b"result 2 11 0 200\r",
        );
    }
    m.write_input(0x30, 1);
    m.write_input(0x3c, 456);
    m.reset();
    CA4.startup(&mut m);
    m.sample(&[0x8093_6666, 0xa200, 0, 0, 0]);
    request(
        &mut m,
        b"down get_properties 2 11\r",
        b"result 2 11 0 200\r",
    );
}

#[test]
fn a_stall_reports_the_correct_dialect_and_recovers_after_a_lost_ack() {
    use super::{POLL, ZA3, ZA4, ZA4_V13, ZA5, ZA5_V18};
    for board in [ZA3, ZA4, ZA4_V13, ZA5, ZA5_V18] {
        let p = board.dialect;
        let mut m = board.boot();
        request(&mut m, p.turn_on, p.accepted);
        m.write_input(0x24, 2);
        m.exchange(b"", b"");
        let event: &[u8] = match board.selector {
            4 | 9 => b"event_occured 6 1 6 \"stuck\"\r",
            _ => b"event fault \"motor_stuck\"\r",
        };
        request(&mut m, b"down none\r", event);
        m.advance(1000, POLL);
        m.exchange(b"down none\r", event);
        request(&mut m, p.read, p.off);
        m.write_input(0x24, 0);
        request(&mut m, p.read, p.off);
        m.reset();
        board.startup(&mut m);
        request(&mut m, b"down none\r", b"");
    }
}
