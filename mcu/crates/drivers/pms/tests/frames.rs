//! Host tests.
use drv_pms::{Counts, FRAME_LEN, Kind, Parser, Reading, decode, encode};
use proptest::prelude::*;

fn reading(kind: Kind, pm25: u16) -> Reading {
    Reading::new(kind, pm25)
}
#[test]
fn roundtrip_and_headers() {
    for kind in [Kind::H42, Kind::H43, Kind::H44] {
        for value in [0, u16::MAX] {
            let r = reading(kind, value);
            assert_eq!(decode(&encode(r)), Some(r));
        }
    }
    let mut f = encode(reading(Kind::H42, 25));
    f[1] = 0;
    assert_eq!(decode(&f), None);
    let mut f = encode(reading(Kind::H42, 25));
    f[3] = 0;
    assert_eq!(decode(&f), None);
    let mut f = encode(reading(Kind::H42, 25));
    f[2] = 1;
    f[31] += 1;
    assert!(decode(&f).is_some());
    let mut f = [0xff; FRAME_LEN];
    f[0] = 0x42;
    f[1] = 0x4d;
    f[3] = 0x1c;
    let sum = f[..30]
        .iter()
        .fold(0u16, |a, &b| a.wrapping_add(u16::from(b)));
    f[30..].copy_from_slice(&sum.to_be_bytes());
    assert!(decode(&f).is_some());
}
#[test]
fn bad_checksum_high() {
    let mut f = encode(reading(Kind::H42, 25));
    f[30] ^= 1;
    assert_eq!(decode(&f), None);
}
#[test]
fn bad_checksum_low() {
    let mut f = encode(reading(Kind::H42, 25));
    f[31] ^= 1;
    assert_eq!(decode(&f), None);
}
fn scan(bytes: &[u8]) -> Vec<Reading> {
    let mut out = Vec::new();
    let mut i = 0;
    while i + FRAME_LEN <= bytes.len() {
        let frame: &[u8; FRAME_LEN] = bytes[i..i + FRAME_LEN].try_into().unwrap();
        if let Some(r) = decode(frame) {
            out.push(r);
            i += FRAME_LEN;
        } else {
            i += 1;
        }
    }
    out
}
fn parse(bytes: &[u8]) -> Vec<Reading> {
    let mut p = Parser::new();
    bytes.iter().filter_map(|b| p.push(*b)).collect()
}
#[test]
fn streaming() {
    let f = encode(reading(Kind::H43, 100));
    for split in 0..=FRAME_LEN {
        let mut p = Parser::new();
        let mut out = Vec::new();
        for chunk in [&f[..split], &f[split..]] {
            out.extend(chunk.iter().filter_map(|b| p.push(*b)));
        }
        assert_eq!(out, vec![reading(Kind::H43, 100)]);
    }
    for prefix in [
        vec![],
        vec![1, 2, 3],
        f[..17].to_vec(),
        vec![0x42, 0x4d, 0, 0x1c],
    ] {
        let mut stream = prefix;
        stream.extend(f);
        stream.extend(f);
        assert_eq!(parse(&stream), scan(&stream));
    }
}
proptest! {
 #[test] fn roundtrip(value in any::<u16>(), kind in 0u8..3) { let k = [Kind::H42, Kind::H43, Kind::H44][usize::from(kind)]; let r = reading(k,value); prop_assert_eq!(decode(&encode(r)), Some(r)); }
 #[test] fn reference(parts in prop::collection::vec((0u8..4, any::<u16>(), prop::collection::vec(prop::sample::select(vec![0, 0x42, 0x43, 0x44, 0x4d, 0x1c, 255]), 0..40)), 0..30)) { let mut s = Vec::new(); for (choice, val, bytes) in parts { if choice == 0 { s.extend(encode(reading(Kind::H42,val))); } else if choice == 1 { let mut f = encode(reading(Kind::H43,val)); f[31] ^= 1; s.extend(f); } else { s.extend(bytes); } } prop_assert_eq!(parse(&s), scan(&s)); }
 #[test] fn arbitrary_no_panic(s in prop::collection::vec(any::<u8>(), 0..2048)) { let _ = parse(&s); }
}

/// Independent floating-point reference for the established Rust curve.
fn rust_h42_reference(raw: u16) -> u16 {
    if raw < 2 {
        return raw;
    }
    let c1 = f64::from_bits(0x3fe3_d70a_3d70_a3d7);
    let c2 = f64::from_bits(0xbf33_a92a_3055_3261);
    let c4 = f64::from_bits(0x3fd8_51eb_851e_b852);
    let x = f64::from(f32::from(raw));
    ((1.0 / (c1 / x - c2) * c4) as u16).min(999)
}
#[test]
fn h42_correction_matches_rust_policy_for_every_raw_value() {
    for raw in 0..=u16::MAX {
        assert_eq!(
            drv_pms::correct_h42(raw),
            rust_h42_reference(raw),
            "raw {raw}"
        );
    }
}
#[test]
fn reported_pm25_corrects_only_header_42() {
    for (raw, shown) in [
        (0, 0),
        (1, 1),
        (2, 1),
        (10, 6),
        (75, 44),
        (300, 160),
        (999, 412),
        (2300, 667),
        (7749, 999),
        (7750, 999),
        (u16::MAX, 999),
    ] {
        assert_eq!(reading(Kind::H42, raw).reported_pm25(), shown, "raw {raw}");
    }
    for kind in [Kind::H43, Kind::H44] {
        for raw in [0, 1, 75, 2300] {
            assert_eq!(reading(kind, raw).reported_pm25(), raw);
        }
    }
}

/// Build a frame byte by byte, independently of `encode`.
fn wire(header: u8, words: [u16; 13]) -> [u8; FRAME_LEN] {
    let mut f = [0u8; FRAME_LEN];
    f[0] = header;
    f[1] = 0x4d;
    f[3] = 0x1c;
    for (i, w) in words.iter().enumerate() {
        f[4 + 2 * i] = (w >> 8) as u8;
        f[5 + 2 * i] = (w & 0xff) as u8;
    }
    let sum: u16 = f[..30].iter().map(|&b| u16::from(b)).sum();
    f[30] = (sum >> 8) as u8;
    f[31] = (sum & 0xff) as u8;
    f
}

/// The header-0x42 sensor in the bench purifier (2026-12-04): PM 14/20/20 at CF=1, word 3 = 656,
/// atmospheric PM2.5/PM10 20/21, counts 3774/1032/148/12/0/0, version byte 0x9A.
#[test]
fn full_frame_header_42_bench() {
    let words = [14, 20, 20, 656, 20, 21, 3774, 1032, 148, 12, 0, 0, 0x9A00];
    let f = wire(0x42, words);
    let r = decode(&f).unwrap();
    assert_eq!(r, Reading::from_words(Kind::H42, words));
    assert_eq!(encode(r), f);
    assert_eq!(r.kind(), Kind::H42);
    assert_eq!(r.pm25(), 20);
    assert_eq!(r.reported_pm25(), 12);
    assert_eq!(r.pm1(), Some(14));
    assert_eq!(r.pm10(), Some(20));
    assert_eq!(r.pm1_atm(), None, "word 3 is not PM1.0 on this sensor");
    assert_eq!(r.fan_speed(), Some(656));
    assert_eq!(r.pm25_atm(), 20);
    assert_eq!(r.pm10_atm(), Some(21));
    assert_eq!(
        r.counts(),
        Some(Counts {
            um0_3: 3774,
            um0_5: 1032,
            um1_0: 148,
            um2_5: 12,
            um5_0: 0,
            um10: 0
        })
    );
    assert_eq!((r.version(), r.error()), (0x9A, 0));
}

/// The header-0x43 sensor (PM2008MZ): only PM2.5, repeated as the atmospheric value; version 0x80.
#[test]
fn full_frame_header_43_reports_only_pm25() {
    let words = [0, 2300, 0, 0, 2300, 0, 0, 0, 0, 0, 0, 0, 0x8000];
    let r = decode(&wire(0x43, words)).unwrap();
    assert_eq!(r.pm25(), 2300);
    assert_eq!(r.reported_pm25(), 2300);
    assert_eq!(r.pm25_atm(), 2300);
    assert_eq!(
        (r.pm1(), r.pm10(), r.pm1_atm(), r.pm10_atm()),
        (None, None, None, None)
    );
    assert_eq!(r.counts(), None);
    assert_eq!((r.version(), r.error()), (0x80, 0));
}

/// Header 0x44 has not been seen; it is decoded with the manual's full layout.
#[test]
fn full_frame_header_44_uses_manual_layout() {
    let words = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 0x0102];
    let r = decode(&wire(0x44, words)).unwrap();
    assert_eq!(r.words(), &words);
    assert_eq!((r.pm1(), r.pm25(), r.pm10()), (Some(1), 2, Some(3)));
    assert_eq!(
        (r.pm1_atm(), r.pm25_atm(), r.pm10_atm()),
        (Some(4), 5, Some(6))
    );
    assert_eq!(r.counts().unwrap().um10, 12);
    assert_eq!((r.version(), r.error()), (1, 2));
}

proptest! {
 #[test] fn full_roundtrip(words in prop::array::uniform13(any::<u16>()), kind in 0u8..3) {
     let k = [Kind::H42, Kind::H43, Kind::H44][usize::from(kind)];
     let f = wire(k.header(), words);
     let r = decode(&f).unwrap();
     prop_assert_eq!(r.words(), &words);
     prop_assert_eq!(encode(r), f);
 }
}

#[test]
fn mb3_rust_calibration_before_profile_extraction() {
    // Characterize the deployed Rust equation independently of other calibration policies.
    for (raw, expected) in [(75, 44), (300, 160)] {
        assert_eq!(reading(Kind::H42, raw).reported_pm25(), expected);
    }
}

/// Keep the replay evidence separate from the calibration actually shipped.
/// Synthetic H42 frames in stock parsers mb3 0017, mb5 0023 and vb4 0027
/// yielded the same values through autodetection and fixed mode.
#[test]
fn h42_stock_parser_and_rust_calibration_are_distinct() {
    for (raw, stock, rust) in [
        (0, 0, 0),
        (1, 0, 1),
        (40, 24, 24),
        (75, 47, 44),
        (300, 215, 160),
        (496, 399, 245),
        (800, 799, 353),
        (999, 1185, 412),
        (1000, 999, 413),
    ] {
        let stock_curve = match raw {
            0 | 1 => 0,
            1000.. => 999,
            _ => ((1.0 / (0.62 / f64::from(raw) - 0.0003)) * 0.38) as u16,
        };
        assert_eq!(stock_curve, stock);
        assert_eq!(drv_pms::correct_h42(raw), rust);
    }
}
