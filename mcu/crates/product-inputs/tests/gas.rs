//! Synthetic SGP responses, including an independent dynamic sequence.
use drv_sensirion::encode;
use product_inputs::{FrameError, Gas, Reading, gas::*};

fn climate(degrees: i16, percent: u16) -> Reading {
    Reading {
        temp_decic: degrees * 10,
        rh_permille: percent * 10,
    }
}

#[test]
fn the_first_samples_and_every_sixth_compensation_match_the_original() {
    let mut gas = Gas::new();
    for (i, voc_index) in [45, 49, 55, 61, 69, 78, 87, 97, 108, 120, 131, 143]
        .into_iter()
        .enumerate()
    {
        let ethanol = 19500 - i as u16 * 100;
        let sample = gas
            .sample(&encode(12345, ethanol), Some(climate(22, 48)))
            .unwrap();
        assert_eq!(sample.voc_index, voc_index, "sample {i}");
        assert_eq!(
            sample.compensate,
            ((i + 1) % 6 == 0).then_some([0x20, 0x61, 0x09, 0x86, 0x9e])
        );
    }
}
#[test]
fn the_gas_index_follows_a_signal_that_rises_and_falls_also_after_a_restore() {
    let mut gas = Gas::new();
    let mut outputs = [0; 160];
    for (i, value) in outputs.iter_mut().enumerate() {
        let signal = if i < 12 {
            19500 - i * 100
        } else {
            17500 + (i * 89) % 4500
        };
        *value = gas
            .sample(&encode(12345, signal as u16), None)
            .unwrap()
            .voc_index;
    }
    for (i, expected) in [
        (12, 152),
        (17, 163),
        (20, 154),
        (25, 130),
        (35, 85),
        (60, 213),
        (78, 175),
        (115, 254),
        (159, 205),
    ] {
        assert_eq!(outputs[i], expected, "sample {i}");
    }
    let bytes = gas.state();
    let mut restored = Gas::restore(&bytes).unwrap();
    for (i, expected) in [220, 213, 205, 196].into_iter().enumerate() {
        let reading = restored
            .sample(&encode(12345, 18000 + i as u16 * 300), None)
            .unwrap();
        assert_eq!(reading.voc_index, expected, "restored {i}");
    }
    assert!(Gas::restore(&[255; 24]).is_none());
    assert!(Gas::restore(&[0; 24]).is_none());
}
#[test]
fn the_humidity_compensation_matches_known_values() {
    for (t, rh, bytes) in [
        (0, 40, [1, 0xf0, 0xf7]),
        (12, 42, [4, 0x99, 0xb3]),
        (22, 48, [9, 0x86, 0x9e]),
        (28, 75, [0x14, 0xbe, 0xcc]),
        (36, 66, [0x1c, 0x2d, 0x91]),
        (40, 90, [0x2d, 0xe2, 0xbe]),
    ] {
        assert_eq!(compensation(climate(t, rh))[2..], bytes);
    }
}

#[test]
fn a_damaged_gas_frame_changes_nothing() {
    let mut gas = Gas::new();
    let state = gas.state();
    for i in [2, 5] {
        let mut data = encode(12345, 19500);
        data[i] ^= 1;
        assert_eq!(gas.sample(&data, None), Err(FrameError::Crc));
        assert_eq!(state, gas.state());
    }
}

#[test]
fn the_feature_word_says_whether_the_sensor_is_known_and_takes_the_humidity() {
    fn word(value: u16) -> [u8; 3] {
        let [a, b] = value.to_be_bytes();
        [a, b, drv_sensirion::crc8([a, b])]
    }
    let mut serial = [0; 9];
    for (out, value) in serial.as_chunks_mut::<3>().0.iter_mut().zip([10, 11, 12]) {
        *out = word(value);
    }
    for feature in 0..=255 {
        assert_eq!(
            identify(&serial, &word(feature)).is_ok(),
            (9..=63).contains(&feature)
        );
        assert_eq!(supports_compensation(feature), (32..=63).contains(&feature));
    }
    for high in 0..=255 {
        assert_eq!(
            identify(&serial, &word((high << 8) | 0x21)).is_ok(),
            high & 0xf1 == 0
        );
    }
    serial[5] ^= 1;
    assert_eq!(identify(&serial, &word(0x21)), Err(FrameError::Crc));
}

#[test]
fn native_iaq_is_available_only_for_known_sgp30_measurement_commands() {
    for version in [0x0020, 0x0021, 0x0022] {
        assert_eq!(iaq_delay_ms(version), Some(12));
        assert_eq!(raw_delay_ms(version), 25);
    }
    assert_eq!(iaq_delay_ms(0x0009), Some(50));
    assert_eq!(raw_delay_ms(0x0009), 200);
    for other in [0x0000, 0x0010, 0x0023, 0x0122, 0x0822, 0x1022, 0xffff] {
        assert_eq!(iaq_delay_ms(other), None);
    }
}

#[test]
fn iaq_requires_its_own_crc_checked_words_and_warmup_after_each_start() {
    let zero = encode(400, 0);
    let response = encode(650, 2000);
    let mut iaq = Iaq::started(6000);
    assert_eq!(iaq.ppb(&zero, 7000), Ok(None));
    assert_eq!(iaq.ppb(&zero, 20999), Ok(None));
    assert_eq!(iaq.ppb(&zero, 21000), Ok(Some(0)));
    assert_eq!(iaq.ppb(&response, 22000), Ok(Some(2000)));
    for i in [2, 5] {
        let mut data = response;
        data[i] ^= 1;
        assert_eq!(iaq.ppb(&data, 23000), Err(FrameError::Crc));
    }
    for bad in [encode(399, 0), encode(60001, 0), encode(400, 60001)] {
        assert_eq!(iaq.ppb(&bad, 24000), Err(FrameError::Invalid));
    }
    assert_eq!(iaq.ppb(&encode(60000, 60000), 25000), Ok(Some(60000)));
    let mut restarted = Iaq::started(26000);
    assert_eq!(restarted.ppb(&zero, 27000), Ok(None));
}

#[test]
fn raw_echo_at_startup_cannot_be_mistaken_for_native_ppb() {
    let raw = encode(12345, 19500);
    let mut iaq = Iaq::started(0);
    assert_eq!(iaq.ppb(&raw, 1000), Err(FrameError::Invalid));
    assert_eq!(iaq.ppb(&raw, 16000), Err(FrameError::Invalid));
}

#[test]
fn an_invalid_raw_word_cannot_refresh_an_earlier_index() {
    let mut gas = Gas::new();
    gas.sample(&encode(12345, 19500), None).unwrap();
    let state = gas.state();
    for invalid in [0, 65000, 65535] {
        assert_eq!(
            gas.sample(&encode(12345, invalid), None),
            Err(FrameError::Invalid)
        );
        assert_eq!(gas.state(), state);
    }
}

#[test]
fn missing_the_entire_iaq_startup_signature_requires_a_new_start() {
    let mut iaq = Iaq::started(0);
    let mut corrupt = encode(400, 0);
    corrupt[2] ^= 1;
    for second in 1..15 {
        assert_eq!(iaq.ppb(&corrupt, second * 1000), Err(FrameError::Crc));
    }
    assert_eq!(iaq.ppb(&encode(650, 2000), 16000), Err(FrameError::Invalid));
    iaq = Iaq::started(17000);
    assert_eq!(iaq.ppb(&encode(400, 0), 18000), Ok(None));
    assert_eq!(iaq.ppb(&encode(650, 2000), 32000), Ok(Some(2000)));
}
