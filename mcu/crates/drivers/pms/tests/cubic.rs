//! Host tests for the Cubic request/answer protocol, with answers recorded from a sensor.
use drv_pms::cubic::{self, AnswerParser, Identity, uncalibrate};
use proptest::prelude::*;

fn parse(bytes: &[u8]) -> Vec<(u8, Vec<u8>)> {
    let mut p = AnswerParser::new();
    bytes
        .iter()
        .filter_map(|b| p.push(*b))
        .map(|a| (a.cmd, a.data().to_vec()))
        .collect()
}

const VERSION: &[u8] = &[
    0x16, 0x0E, 0x1E, 0x50, 0x4D, 0x20, 0x56, 0x33, 0x2E, 0x30, 0x31, 0x2E, 0x31, 0x2E, 0x30, 0x31,
    0xFB,
];
const SERIAL: &[u8] = &[
    0x16, 0x0B, 0x1F, 0x00, 0x00, 0x00, 0x7D, 0x10, 0x69, 0x04, 0x0D, 0x02, 0xB9, 0xFE,
];
const CALIBRATION: &[u8] = &[0x16, 0x02, 0x07, 0x73, 0x6E];

#[test]
fn requests_have_valid_checksums() {
    for r in [
        cubic::REQ_VERSION,
        cubic::REQ_SERIAL,
        cubic::REQ_CALIBRATION,
    ] {
        assert_eq!(r.iter().fold(0u8, |a, b| a.wrapping_add(*b)), 0);
    }
}

#[test]
fn recorded_answers_between_noise_give_the_identity() {
    // A Plantower frame tail and noise before, between and after the answers.
    let mut s = vec![0x43, 0x4D, 0x00, 0x1C, 0x16, 0x99];
    s.extend_from_slice(VERSION);
    s.extend_from_slice(&[0x16, 0x01]);
    s.extend_from_slice(SERIAL);
    s.extend_from_slice(CALIBRATION);
    s.extend_from_slice(&[0x16, 0x02, 0x0B, 0x07, 0xD6]);
    let answers = parse(&s);
    assert_eq!(answers.len(), 4, "{answers:x?}");
    let mut p = AnswerParser::new();
    let mut id = Identity::default();
    for b in &s {
        if let Some(a) = p.push(*b) {
            id.take(&a);
        }
    }
    assert_eq!(id.version.unwrap().as_bytes(), b"PM V3.01.1.01");
    assert_eq!(id.serial, Some([0, 125, 4201, 1037, 697]));
    assert_eq!(id.calibration, Some(115));
}

#[test]
fn a_wrong_checksum_and_an_impossible_coefficient_are_ignored() {
    let mut bad = CALIBRATION.to_vec();
    bad[4] ^= 1;
    assert!(parse(&bad).is_empty());
    let mut id = Identity::default();
    let mut p = AnswerParser::new();
    // Coefficient 200 (0xC8) is outside 70…150: CS = 256 - (0x16+0x02+0x07+0xC8) = 0x19.
    for b in [0x16, 0x02, 0x07, 0xC8, 0x19] {
        if let Some(a) = p.push(b) {
            id.take(&a);
        }
    }
    assert_eq!(id.calibration, None);
}

#[test]
fn uncalibrate_divides_by_the_coefficient() {
    assert_eq!(uncalibrate(100, 115), 86);
    assert_eq!(uncalibrate(2300, 115), 2000);
    assert_eq!(uncalibrate(0, 115), 0);
    assert_eq!(uncalibrate(100, 100), 100);
    assert_eq!(uncalibrate(100, 70), 142);
    assert_eq!(uncalibrate(u16::MAX, 70), u16::MAX);
    assert_eq!(uncalibrate(100, 69), 100);
    assert_eq!(uncalibrate(100, 151), 100);
}

proptest! {
    #[test]
    fn any_bytes_are_parsed_without_a_panic(s in prop::collection::vec(any::<u8>(), 0..2048)) {
        let _ = parse(&s);
    }

    #[test]
    fn an_answer_is_found_after_any_bytes(prefix in prop::collection::vec(any::<u8>(), 0..80)) {
        let mut s = prefix;
        s.extend_from_slice(&[0; 60]);
        s.extend_from_slice(SERIAL);
        let answers = parse(&s);
        prop_assert_eq!(answers.last().map(|a| a.0), Some(0x1F));
    }
}

#[test]
fn short_and_full_measurement_answers_have_distinct_payload_lengths() {
    // A valid 0B reply alone establishes neither the full layout nor a channel.
    let short = [0x16, 0x02, 0x0b, 0x07, 0xd6];
    let mut full = vec![0x16, 0x35, 0x0b];
    let payload: Vec<u8> = (0..52).collect();
    full.extend_from_slice(&payload);
    full.push(full.iter().fold(0u8, |sum, byte| sum.wrapping_sub(*byte)));
    assert_eq!(full.len(), 56);
    let mut bytes = short.to_vec();
    bytes.extend_from_slice(&full);
    assert_eq!(parse(&bytes), [(0x0b, vec![7]), (0x0b, payload)]);
    let mut parser = AnswerParser::new();
    let mut identity = Identity::default();
    for answer in bytes.into_iter().filter_map(|b| parser.push(b)) {
        assert!(!identity.take(&answer));
    }
    assert_eq!(identity, Identity::default());
}
