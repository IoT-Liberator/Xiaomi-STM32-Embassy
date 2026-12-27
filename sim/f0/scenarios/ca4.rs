//! SHT3x frame integrity and independent CA4 observations on the radio.

use super::{request, CA4};

#[test]
fn bad_climate_data_does_not_hide_water_fault_or_speed() {
    const READ: &[u8] = b"down get_properties 3 7 3 8 3 9 2 2 2 7 7 1\r";
    // SHT3x raw 0x6666 and 0x8000, each followed by a Sensirion CRC.
    const VALID: [u32; 5] = [0x8093_6666, 0xa200, 0, 128, 2000];
    const RESPONSE: &[u8] = b"result 3 7 0 25.0 3 8 0 77.0 3 9 0 50 2 2 0 0 2 7 0 128 7 1 0 2000\r";
    let mut m = CA4.boot();
    m.sample(&VALID);
    request(&mut m, READ, RESPONSE);
    for corrupt in [
        [VALID[0] ^ 0x1_0000, VALID[1]],
        [VALID[0], VALID[1] ^ 0x100],
    ] {
        m.sample(&[corrupt[0], corrupt[1], 3, 0, 0]);
        request(
            &mut m,
            READ,
            b"result 3 7 -4004 3 8 -4004 3 9 -4004 2 2 0 3 2 7 0 0 7 1 0 0\r",
        );
        m.sample(&VALID);
        request(&mut m, READ, RESPONSE);
    }
    m.sample(&[VALID[0], VALID[1], 16, 129, 2001]);
    request(
        &mut m,
        READ,
        b"result 3 7 0 25.0 3 8 0 77.0 3 9 0 50 2 2 -4004 2 7 -4004 7 1 -4004\r",
    );
    m.sample(&[u32::MAX; 5]);
    request(
        &mut m,
        READ,
        b"result 3 7 -4004 3 8 -4004 3 9 -4004 2 2 -4004 2 7 -4004 7 1 -4004\r",
    );
}

#[test]
fn climate_only_sample_after_reset_cannot_revive_water_or_speed() {
    let mut m = CA4.boot();
    m.sample(&[0x8093_6666, 0xa200, 0, 124, 342]);
    m.reset();
    CA4.startup(&mut m);
    m.sample(&[0x8093_6666, 0xa200]);
    request(
        &mut m,
        b"down get_properties 2 7 7 1 3 9\r",
        b"result 2 7 -4004 7 1 -4004 3 9 0 50\r",
    );
}

#[test]
fn raw_temperature_rounds_once_per_scale_and_checks_the_frame_first() {
    const READ: &[u8] = b"down get_properties 3 7 3 8 3 9\r";
    let mut m = CA4.boot();
    // 0x4c00 is 6.9539 °C or 44.5170 °F. Converting 7.0 °C gives 44.6 °F.
    m.sample(&[0x80bc_004c, 0xa200]);
    request(&mut m, READ, b"result 3 7 0 7.0 3 8 0 44.5 3 9 0 50\r");
    // 0x1000 is -34.0623 °C or -29.3122 °F.
    m.sample(&[0x80ef_0010, 0xa200]);
    request(&mut m, READ, b"result 3 7 0 -34.1 3 8 0 -29.3 3 9 0 50\r");

    // Signed integer tenths have a single zero, even when approaching from below.
    m.sample(&[0x8095_d227, 0xa200]);
    request(&mut m, READ, b"result 3 7 0 -17.8 3 8 0 0.0 3 9 0 50\r");
    m.sample(&[0x80ab_d341, 0xa200]);
    request(&mut m, READ, b"result 3 7 0 0.0 3 8 0 32.0 3 9 0 50\r");

    // A valid CRC cannot make an all-ones sensor word valid.
    for sample in [[0x80ac_ffff, 0xa200], [0xffbc_004c, 0xacff]] {
        m.sample(&sample);
        request(&mut m, READ, b"result 3 7 -4004 3 8 -4004 3 9 -4004\r");
    }
}

#[test]
fn unknown_addresses_cannot_shift_statuses_or_discard_a_valid_neighbour() {
    let mut m = CA4.boot();
    for (fields, statuses, target) in [
        ("99 99 0 2 6 44", "99 99 -4003 2 6 0", 44),
        ("2 6 45 2 99 0 2 6 46", "2 6 0 2 99 -4003 2 6 0", 46),
        ("2 6 47 99 99 0", "2 6 0 99 99 -4003", 47),
    ] {
        let set = format!("down set_properties {fields}\r");
        let reply = format!("result {statuses}\r");
        request(&mut m, set.as_bytes(), reply.as_bytes());
        let reply = format!("result 99 99 -4001 2 6 0 {target} 2 4 -4001\r");
        request(
            &mut m,
            b"down get_properties 99 99 2 6 2 4\r",
            reply.as_bytes(),
        );
    }
}

#[test]
fn empty_water_rejects_the_level_but_preserves_the_rest_of_a_batch() {
    let mut m = CA4.boot();
    for (water, status) in [(0, -4002), (64, 0), (0, -4002)] {
        m.sample(&[0x8093_6666, 0xa200, 0, water, 0]);
        let result = format!("result 2 6 0 2 5 {status} 2 1 0\r");
        request(
            &mut m,
            b"down set_properties 2 6 51 2 5 1 2 1 false\r",
            result.as_bytes(),
        );
        let read = format!("result 2 7 0 {water} 2 6 0 51 2 1 0 false\r");
        request(
            &mut m,
            b"down get_properties 2 7 2 6 2 1\r",
            read.as_bytes(),
        );
    }
}

#[test]
fn rejected_writes_preserve_live_data_and_the_last_committed_preferences() {
    let mut m = CA4.boot();
    m.write_input(0x30, 1);
    // The reserved word of the old auxiliary triplet is not a sensor.
    m.write_input(0x34, u32::MAX);
    m.write_input(0x38, 29);
    m.write_input(0x3c, 451);
    m.sample(&[0x8093_6666, 0xa200, 0, 0, 317]);

    // A missing address must not shift either neighbour in a mixed response.
    let read = b"down get_properties 2 3 2 9 2 10 2 4 2 11 7 1 3 8\r";
    let live = b"result 2 3 -4001 2 9 0 0 2 10 0 29 2 4 -4001 2 11 0 451 7 1 0 317 3 8 0 77.0\r";
    request(&mut m, read, live);
    request(
        &mut m,
        b"down set_properties 2 6 62 2 5 1 99 99 1 5 2 2\r",
        b"result 2 6 0 2 5 -4002 99 99 -4003 5 2 0\r",
    );
    request(
        &mut m,
        b"down set_properties 2 11 220 2 6 81 5 2 3 7 1 1\r",
        b"result 2 11 -4002 2 6 -4002 5 2 -4002 7 1 -4002\r",
    );
    request(&mut m, read, live);
    m.reset();
    CA4.startup(&mut m);
    request(
        &mut m,
        b"down get_properties 2 6 5 2 2 1 2 11 7 1 3 8\r",
        b"result 2 6 0 62 5 2 0 2 2 1 0 false 2 11 0 200 7 1 -4004 3 8 -4004\r",
    );
}

#[test]
fn powered_seconds_follow_clock_boundaries_and_checkpoint_at_power_off() {
    fn seconds(m: &mut super::Machine, expected: u32) {
        let reply = format!("result 2 9 0 {expected}\r");
        request(m, b"down get_properties 2 9\r", reply.as_bytes());
    }

    let mut m = CA4.boot();
    let radio = CA4.dialect;
    seconds(&mut m, 0);
    // Each request advances the application clock by 200 ms. Power starts
    // at 400 ms and the first tick occurs at 1,000 ms, even with no water.
    m.sample(&[0x8093_6666, 0xa200, 0, 0, 0]);
    request(&mut m, radio.turn_on, radio.accepted);
    for expected in [0, 0, 1] {
        seconds(&mut m, expected);
    }
    request(
        &mut m,
        b"down set_properties 2 9 99 2 6 62\r",
        b"result 2 9 -4002 2 6 0\r",
    );
    request(&mut m, b"down set_properties 2 1 false\r", radio.accepted);
    for _ in 0..4 {
        seconds(&mut m, 1);
    }
    m.reset();
    CA4.startup(&mut m);
    seconds(&mut m, 1);
    request(&mut m, radio.turn_on, radio.accepted);
    for expected in [1, 1, 2] {
        seconds(&mut m, expected);
    }
    // A preference change while on must not save the unfinished run.
    request(&mut m, b"down set_properties 2 6 57\r", b"result 2 6 0\r");
    m.reset();
    CA4.startup(&mut m);
    request(
        &mut m,
        b"down get_properties 2 1 2 6 2 9\r",
        b"result 2 1 0 false 2 6 0 57 2 9 0 1\r",
    );
}

#[test]
fn offline_power_time_merges_once_and_a_corrupt_checkpoint_falls_back() {
    fn run_one_second(m: &mut super::Machine) {
        let radio = CA4.dialect;
        request(m, radio.turn_on, radio.accepted);
        for _ in 0..3 {
            request(m, radio.read, radio.on);
        }
        request(m, b"down set_properties 2 1 false\r", radio.accepted);
    }

    let mut m = CA4.boot();
    run_one_second(&mut m);
    m.write_input(0x40, 1); // The next boot cannot read the previous run.
    m.reset();
    CA4.startup(&mut m);
    run_one_second(&mut m);
    m.write_input(0x40, 0);
    m.exchange(b"", b"");
    m.reset();
    CA4.startup(&mut m);
    let read = b"down get_properties 2 1 2 9\r";
    request(&mut m, read, b"result 2 1 0 false 2 9 0 2\r");

    // Flip a counter bit in slot B without updating its checksum.
    m.write_input(0x68, m.output(0x68) ^ 1);
    m.reset();
    CA4.startup(&mut m);
    request(&mut m, read, b"result 2 1 0 false 2 9 0 1\r");
}

#[test]
fn revision_startup_values_and_explicit_overrides_are_independent_of_speed() {
    let mut m = CA4.boot();
    let read = b"down get_properties 2 10 2 11 7 1\r";
    request(&mut m, read, b"result 2 10 0 0 2 11 0 200 7 1 -4004\r");

    for (byte, word, expected) in [
        (255, 65_535, "result 2 10 0 255 2 11 0 65535 7 1 0 371\r"),
        (256, 501, "result 2 10 -4004 2 11 0 501 7 1 0 371\r"),
        (30, 65_536, "result 2 10 0 30 2 11 -4004 7 1 0 371\r"),
    ] {
        m.write_input(0x30, 1);
        m.write_input(0x38, byte);
        m.write_input(0x3c, word);
        m.sample(&[0x8093_6666, 0xa200, 0, 0, 371]);
        request(&mut m, read, expected.as_bytes());
        m.sample(&[0x8093_6666, 0xa200, 0, 0, 580]);
        request(&mut m, read, b"result 2 10 0 0 2 11 0 200 7 1 0 580\r");
    }
}

#[test]
fn initialized_preferences_survive_off_and_yield_to_an_explicit_record() {
    let mut m = CA4.boot();
    let read = b"down get_properties 2 1 2 6 2 8 4 1 5 2 6 1 2 5 7 5\r";
    let initial = b"result 2 1 0 false 2 6 0 70 2 8 0 true 4 1 0 true 5 2 0 2 6 1 0 false 2 5 0 0 7 5 0 false\r";
    request(&mut m, read, initial);
    request(
        &mut m,
        b"down set_properties 2 1 false\r",
        b"result 2 1 0\r",
    );
    request(&mut m, read, initial);
    m.reset();
    CA4.startup(&mut m);
    request(&mut m, read, initial);

    request(
        &mut m,
        b"down set_properties 2 6 46 2 8 false 4 1 false 5 2 0\r",
        b"result 2 6 0 2 8 0 4 1 0 5 2 0\r",
    );
    let saved = b"result 2 1 0 false 2 6 0 46 2 8 0 false 4 1 0 false 5 2 0 0 6 1 0 false 2 5 0 0 7 5 0 false\r";
    request(&mut m, read, saved);
    m.reset();
    CA4.startup(&mut m);
    request(&mut m, read, saved);
}

#[test]
fn missing_addresses_never_hide_adjacent_results_or_change_preferences() {
    let mut m = CA4.boot();
    m.sample(&[0x8093_6666, 0xa200, 0, 0, 317]);
    request(
        &mut m,
        b"down set_properties 2 1 false 2 6 46\r",
        b"result 2 1 0 2 6 0\r",
    );
    request(
        &mut m,
        b"down get_properties 2 1 2 11 3 8 7 1 99 99\r",
        b"result 2 1 0 false 2 11 0 200 3 8 0 77.0 7 1 0 317 99 99 -4001\r",
    );
    request(
        &mut m,
        b"down set_properties 99 99 1\r",
        b"result 99 99 -4003\r",
    );
    request(
        &mut m,
        b"down get_properties 2 1 2 3 2 4 2 9 2 10 2 11\r",
        b"result 2 1 0 false 2 3 -4001 2 4 -4001 2 9 0 0 2 10 0 0 2 11 0 200\r",
    );
    m.reset();
    CA4.startup(&mut m);
    request(
        &mut m,
        b"down get_properties 2 1 2 6\r",
        b"result 2 1 0 false 2 6 0 46\r",
    );
}

#[test]
fn ca4_0017_rejects_writes_to_the_unavailable_property() {
    let mut m = CA4.boot();
    request(
        &mut m,
        b"down set_properties 2 1 false 2 6 45\r",
        b"result 2 1 0 2 6 0\r",
    );
    request(
        &mut m,
        b"down set_properties 2 3 1\r",
        b"result 2 3 -4002\r",
    );
    request(
        &mut m,
        b"down set_properties 2 3 99 2 6 46\r",
        b"result 2 3 -4002 2 6 0\r",
    );
    request(
        &mut m,
        b"down set_properties 2 6 47 2 3 2\r",
        b"result 2 6 0 2 3 -4002\r",
    );
    request(
        &mut m,
        b"down get_properties 2 3 2 6 2 3\r",
        b"result 2 3 -4001 2 6 0 47 2 3 -4001\r",
    );
}
