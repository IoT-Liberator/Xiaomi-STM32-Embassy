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
fn first_twelve_samples_and_humidity_cadence() {
    let mut gas = Gas::new();
    for (i, tvoc) in [45, 49, 55, 61, 69, 78, 87, 97, 108, 120, 131, 143]
        .into_iter()
        .enumerate()
    {
        let ethanol = 19500 - i as u16 * 100;
        let sample = gas
            .sample(&encode(12345, ethanol), Some(climate(22, 48)))
            .unwrap();
        assert_eq!(sample.tvoc, tvoc, "sample {i}");
        assert_eq!(sample.band, u8::from(i >= 3));
        assert_eq!((sample.ethanol, sample.hydrogen), (ethanol, 12345));
        assert_eq!(
            sample.compensate,
            ((i + 1) % 6 == 0).then_some([0x20, 0x61, 0x09, 0x86, 0x9e])
        );
    }
    for (tvoc, expected) in [
        (0, 0),
        (60, 0),
        (61, 1),
        (300, 1),
        (301, 2),
        (400, 2),
        (401, 3),
        (500, 3),
    ] {
        assert_eq!(band(tvoc), expected);
    }
}
#[test]
fn nonmonotone_history_and_recovery() {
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
            .tvoc;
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
        assert_eq!(reading.tvoc, expected, "restored {i}");
    }
    assert!(Gas::restore(&[255; 24]).is_none());
    assert!(Gas::restore(&[0; 24]).is_none());
}
#[test]
fn compensation_and_crc() {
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
fn startup_words_and_feature_families() {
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
