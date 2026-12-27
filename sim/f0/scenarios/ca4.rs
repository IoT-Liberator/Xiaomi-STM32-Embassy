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
