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
