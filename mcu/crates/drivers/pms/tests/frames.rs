//! Frames of the particle sensors: decoding, encoding, and finding them in a stream.
use drv_pms::{CoarseIndex, FRAME_LEN, Kind, Parser, Reading, decode, encode};
use proptest::prelude::*;

fn reading(kind: Kind, pm25: u16) -> Reading {
    Reading::new(kind, pm25)
}
#[test]
fn both_ends_of_the_range_survive_encoding_for_every_kind() {
    for kind in [Kind::H42, Kind::H43, Kind::H44] {
        for value in [0, u16::MAX] {
            let r = reading(kind, value);
            assert_eq!(decode(&encode(r)), Some(r));
        }
    }
}
fn update_checksum(frame: &mut [u8; FRAME_LEN]) {
    let sum = frame[..30].iter().map(|&v| u16::from(v)).sum::<u16>();
    frame[30..].copy_from_slice(&sum.to_be_bytes());
}

#[test]
fn a_frame_needs_its_second_header_byte_and_low_length_byte_even_with_a_valid_checksum() {
    for kind in [Kind::H42, Kind::H43, Kind::H44] {
        for index in [1, 3] {
            let mut frame = encode(reading(kind, 25));
            frame[index] = 0;
            update_checksum(&mut frame);
            assert_eq!(decode(&frame), None, "{kind:?} byte {index}");
        }
    }
}

#[test]
fn the_high_length_byte_affects_the_checksum_but_does_not_select_the_frame_size() {
    for kind in [Kind::H42, Kind::H43, Kind::H44] {
        let sample = reading(kind, 25);
        let mut frame = encode(sample);
        frame[2] = 1;
        assert_eq!(decode(&frame), None);
        update_checksum(&mut frame);
        assert_eq!(decode(&frame), Some(sample));
    }
    let mut frame = [0xff; FRAME_LEN];
    frame[0] = 0x42;
    frame[1] = 0x4d;
    frame[3] = 0x1c;
    update_checksum(&mut frame);
    assert!(decode(&frame).is_some());
}

#[test]
fn a_wrong_high_byte_of_the_checksum_is_refused() {
    let mut f = encode(reading(Kind::H42, 25));
    f[30] ^= 1;
    assert_eq!(decode(&f), None);
}
#[test]
fn a_wrong_low_byte_of_the_checksum_is_refused() {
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
fn a_frame_is_found_after_noise_and_in_pieces() {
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
/// Bytes that occur in headers, so that false starts are frequent.
fn header_like_bytes() -> impl Strategy<Value = Vec<u8>> {
    let byte = prop::sample::select(vec![0, 0x42, 0x43, 0x44, 0x4d, 0x1c, 255]);
    prop::collection::vec(byte, 0..40)
}

proptest! {
    #[test]
    fn any_pm25_value_survives_encoding(value in any::<u16>(), kind in 0u8..3) {
        let k = [Kind::H42, Kind::H43, Kind::H44][usize::from(kind)];
        let r = reading(k, value);
        prop_assert_eq!(decode(&encode(r)), Some(r));
    }

    /// Whole frames, frames with a wrong checksum and noise in any order.
    #[test]
    fn the_parser_finds_what_a_plain_scan_finds(
        parts in prop::collection::vec((0u8..4, any::<u16>(), header_like_bytes()), 0..30)
    ) {
        let mut s = Vec::new();
        for (choice, val, bytes) in parts {
            if choice == 0 {
                s.extend(encode(reading(Kind::H42, val)));
            } else if choice == 1 {
                let mut f = encode(reading(Kind::H43, val));
                f[31] ^= 1;
                s.extend(f);
            } else {
                s.extend(bytes);
            }
        }
        prop_assert_eq!(parse(&s), scan(&s));
    }

    #[test]
    fn any_bytes_are_parsed_without_a_panic(s in prop::collection::vec(any::<u8>(), 0..2048)) {
        let _ = parse(&s);
    }
}

/// The conversion of the originals in floating point, as they compute it.
fn h42_in_floating_point(raw: u16) -> u16 {
    match raw {
        0 | 1 => 0,
        1000.. => 999,
        _ => ((1.0 / (0.62 / f64::from(raw) - 0.0003)) * 0.38) as u16,
    }
}
#[test]
fn h42_conversion_matches_the_originals_for_every_raw_value() {
    for raw in 0..=u16::MAX {
        assert_eq!(
            drv_pms::stock_h42(raw),
            h42_in_floating_point(raw),
            "raw {raw}"
        );
        // The 3H keeps 0 and 1 and ends at 999.
        let shown = if raw < 2 {
            raw
        } else {
            h42_in_floating_point(raw).min(999)
        };
        assert_eq!(reading(Kind::H42, raw).reported_pm25(), shown, "raw {raw}");
    }
}
#[test]
fn reported_pm25_corrects_only_header_42() {
    for (raw, shown) in [
        (0, 0),
        (1, 1),
        (2, 1),
        (10, 6),
        (40, 24),
        (75, 47),
        (300, 215),
        (496, 399),
        (800, 799),
        (999, 999),
        (1000, 999),
        (2300, 999),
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

/// A frame recorded from the header-0x42 sensor of a 3H: PM 14/20/20 at CF=1, word 3 = 656,
/// atmospheric PM2.5/PM10 20/21, counts 3774/1032/148/12/0/0, version byte 0x9A.
#[test]
fn a_recorded_h42_frame_gives_all_its_values() {
    let words = [14, 20, 20, 656, 20, 21, 3774, 1032, 148, 12, 0, 0, 0x9A00];
    let f = wire(0x42, words);
    let r = decode(&f).unwrap();
    assert_eq!(r, Reading::from_words(Kind::H42, words));
    assert_eq!(encode(r), f);
    assert_eq!(r.kind(), Kind::H42);
    assert_eq!(r.pm25(), 20);
    assert_eq!(r.reported_pm25(), 12);
    assert_eq!(r.compatibility_pm1(), Some(14));
    assert_eq!(r.compatibility_pm10(), Some(20));
    assert_eq!(r.physical_pm10(), Some(20));
    assert_eq!(r.fan_speed(), Some(656));
    assert_eq!((r.version(), r.error()), (0x9A, 0));
}

/// The header-0x43 sensor (PM2008MZ): only PM2.5, repeated as the atmospheric value; version 0x80.
#[test]
fn an_h43_frame_reports_only_pm25() {
    let words = [0, 2300, 0, 0, 2300, 0, 0, 0, 0, 0, 0, 0, 0x8000];
    let r = decode(&wire(0x43, words)).unwrap();
    assert_eq!(r.pm25(), 2300);
    assert_eq!(r.reported_pm25(), 2300);
    assert_eq!(
        (r.compatibility_pm1(), r.compatibility_pm10(), r.fan_speed()),
        (None, None, None)
    );
    assert_eq!(r.physical_pm10(), None);
    assert_eq!((r.version(), r.error()), (0x80, 0));
}

/// Header 0x44, decoded with the manual's full layout.
#[test]
fn an_h44_frame_has_the_layout_of_the_manual() {
    let words = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 0x0102];
    let r = decode(&wire(0x44, words)).unwrap();
    assert_eq!(r.words(), &words);
    assert_eq!(
        (r.compatibility_pm1(), r.pm25(), r.compatibility_pm10()),
        (Some(1), 2, Some(3))
    );
    assert_eq!(r.physical_pm10(), None);
    assert_eq!(r.fan_speed(), None);
    assert_eq!((r.version(), r.error()), (1, 2));
}

proptest! {
    #[test]
    fn any_words_survive_decoding_and_encoding(words in prop::array::uniform13(any::<u16>()), kind in 0u8..3) {
        let k = [Kind::H42, Kind::H43, Kind::H44][usize::from(kind)];
        let f = wire(k.header(), words);
        let r = decode(&f).unwrap();
        prop_assert_eq!(r.words(), &words);
        prop_assert_eq!(encode(r), f);
    }
}

#[test]
fn raw_diagnostics_retain_status_but_only_h44_uses_it_as_a_selector() {
    use drv_pms::LengthCheck::{BothBytes, LowByte};
    for check in [BothBytes, LowByte] {
        let mut parser = Parser::new();
        for kind in [Kind::H42, Kind::H43, Kind::H44] {
            let mut frame = encode(reading(kind, 25));
            frame[29] = 1;
            update_checksum(&mut frame);
            assert_eq!(decode(&frame).unwrap().error(), 1);
            let accepted = frame
                .into_iter()
                .find_map(|b| parser.push_measurement(b, check));
            assert_eq!(accepted.is_some(), kind == Kind::H44);
            frame[29] = 0;
            frame[2] = 1;
            update_checksum(&mut frame);
            let accepted = frame
                .into_iter()
                .find_map(|b| parser.push_measurement(b, check));
            assert_eq!(accepted.is_some(), check == LowByte);
        }
    }
}

#[test]
fn strict_length_rejection_recovers_a_valid_frame_inside_the_false_candidate() {
    // A damaged prefix and the first 28 bytes of the actual frame happen
    // to sum correctly. The impossible length must still slide by one byte.
    let prefix = [0x42, 0x4d, 1, 0x1c];
    let mut valid = encode(reading(Kind::H44, 75));
    let sum = prefix
        .iter()
        .chain(&valid[..26])
        .copied()
        .map(u16::from)
        .sum::<u16>();
    valid[26..28].copy_from_slice(&sum.to_be_bytes());
    update_checksum(&mut valid);
    let stream = [&prefix[..], &valid].concat();
    assert!(decode(stream[..FRAME_LEN].try_into().unwrap()).is_some());
    let mut parser = Parser::new();
    let result = stream
        .into_iter()
        .find_map(|b| parser.push_measurement(b, drv_pms::LengthCheck::BothBytes));
    assert_eq!(result, decode(&valid));
}

#[test]
fn the_coarse_index_is_limited_to_1_through_100() {
    assert_eq!(CoarseIndex::from_raw(0).get(), 1);
    assert_eq!(CoarseIndex::from_raw(101).get(), 100);
}

#[test]
fn only_h44_has_an_index_and_its_status_selects_the_layout() {
    for (kind, status, upper, expected) in [
        (Kind::H42, 0, 80, None),
        (Kind::H43, 1, 80, None),
        (Kind::H44, 0, 80, Some(8)),
        (Kind::H44, 2, 80, Some(8)),
        (Kind::H44, 1, 80, Some(39)),
        (Kind::H44, 0xf1, 81, Some(39)),
        (Kind::H44, 1, 19, Some(1)),
        (Kind::H44, 1, u16::MAX, Some(100)),
    ] {
        let mut words = [0; 13];
        words[1] = 20;
        words[2] = upper;
        words[3] = 8;
        words[12] = status;
        let frame = Reading::from_words(kind, words);
        assert_eq!(
            CoarseIndex::from_frame(&frame).map(CoarseIndex::get),
            expected
        );
    }
}
