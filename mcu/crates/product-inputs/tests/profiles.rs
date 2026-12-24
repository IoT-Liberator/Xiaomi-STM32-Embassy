//! Synthetic vectors at the wire boundary of each profile.
use drv_pms::{Kind, Reading, encode};
use product_inputs::{Model::*, *};

fn frame(kind: Kind, pm: u16, secondary: u16, flag: u8) -> [u8; 32] {
    let mut fields = [0; 13];
    fields[1] = pm;
    fields[2] = 80;
    fields[3] = secondary;
    fields[12] = u16::from(flag);
    encode(Reading::from_words(kind, fields))
}
fn feed(rx: &mut Particles, bytes: [u8; 32]) -> Option<Sample> {
    bytes.into_iter().find_map(|b| rx.push(b))
}
#[test]
fn elite_layout_is_selected_by_low_nibble_of_byte_29() {
    let mut rx = Particles::new(Meb1);
    for (flag, index) in [(0, 8), (1, 39), (2, 8), (0xf1, 39)] {
        let v = feed(&mut rx, frame(Kind::H44, 20, 8, flag)).unwrap();
        assert_eq!((v.pm25, v.coarse.unwrap().get()), (20, index));
    }
    for (raw, expected) in [(0, 1), (600, 600), (601, 600), (65535, 600)] {
        assert_eq!(
            feed(&mut rx, frame(Kind::H44, raw, 8, 1)).unwrap().pm25,
            expected
        );
    }
    rx.hold_minimum(3, 2);
    for expected in [3, 3, 1] {
        assert_eq!(
            feed(&mut rx, frame(Kind::H44, 1, 8, 1)).unwrap().pm25,
            expected
        );
    }
}
#[test]
fn four_and_pro_keep_original_h42_floating_point_boundaries() {
    for raw in 0..=u16::MAX {
        let expected = match raw {
            0 | 1 => 0,
            1000.. => 999,
            _ => ((1.0 / (0.62 / f64::from(raw) - 0.0003)) * 0.38) as u16,
        };
        assert_eq!(stock_h42(raw), expected, "raw {raw}");
    }
    for model in [Mb5, Vb4] {
        let mut rx = Particles::new(model);
        for (raw, pm) in [
            (1, 0),
            (40, 24),
            (75, 47),
            (300, 215),
            (496, 399),
            (800, 799),
            (999, 1185),
            (1000, 999),
        ] {
            assert_eq!(
                feed(&mut rx, frame(Kind::H42, raw, 50, 1)).unwrap(),
                Sample {
                    pm25: pm,
                    coarse: None
                }
            );
        }
        assert_eq!(feed(&mut rx, frame(Kind::H43, 75, 60, 1)).unwrap().pm25, 75);
        assert!(
            feed(&mut rx, frame(Kind::H44, 75, 60, 1))
                .unwrap()
                .coarse
                .is_none()
        );
        for v in [
            0, 1, 8, 9, 16, 17, 24, 25, 32, 33, 41, 42, 99, 100, 101, 200,
        ] {
            let got = feed(&mut rx, frame(Kind::H44, 75, v, 1))
                .unwrap()
                .coarse
                .map(|i| i.get());
            assert_eq!(got, (model == Vb4).then_some(v.clamp(1, 100) as u8));
        }
    }
}
#[test]
fn smartmi_requires_complete_valid_h44_and_floors_zero() {
    let mut rx = Particles::new(Za1);
    for raw in 0..=1000 {
        assert_eq!(
            feed(&mut rx, frame(Kind::H44, raw, 10, 1)),
            Some(Sample {
                pm25: raw.max(1),
                coarse: None
            })
        );
    }
    for model in [Meb1, Za1] {
        let mut rx = Particles::new(model);
        for kind in [Kind::H42, Kind::H43] {
            assert_eq!(feed(&mut rx, frame(kind, 22, 10, 1)), None);
        }
        let mut f = frame(Kind::H44, 22, 10, 1);
        f[31] ^= 1;
        assert_eq!(feed(&mut rx, f), None);
        f[2] = 1;
        let sum = f[..30].iter().map(|&v| u16::from(v)).sum::<u16>();
        f[30..].copy_from_slice(&sum.to_be_bytes());
        assert_eq!(feed(&mut rx, f), None);
        assert_eq!(feed(&mut rx, frame(Kind::H44, 22, 10, 1)).unwrap().pm25, 22);
    }
}
#[test]
fn climate_commands_crc_and_model_specific_units() {
    for (model, delay, rh) in [
        (Meb1, 20, 565),
        (Mb5, 10, 560),
        (Vb4, 10, 560),
        (Za1, 0, 500),
    ] {
        let request = climate_request(model);
        assert_eq!(request.1, delay);
        if model == Za1 {
            assert_eq!(request.0, &[0xe0, 0]);
            assert_eq!(climate_start(model), Some([0x21, 0x26]));
        } else {
            assert_eq!(request.0, &[0xfd]);
            assert_eq!(climate_start(model), None);
        }
        let mut f = drv_sensirion::encode(32768, 32768);
        let sample = climate(model, &f).unwrap();
        assert_eq!((sample.temp_decic, sample.rh_permille), (425, rh));
        for idx in [2, 5] {
            f[idx] ^= 1;
            assert_eq!(climate(model, &f), Err(FrameError::Crc));
            f[idx] ^= 1;
        }
    }
}
#[test]
fn reader_probe_only_selects_alternate_on_elite() {
    for model in [Meb1, Mb5, Vb4, Za1] {
        for version in [0x18, 0x1a] {
            assert_eq!(reader(model, None, Some(version)), Reader::Clrc663);
        }
        assert_eq!(reader(model, None, None), Reader::Unknown);
        assert_eq!(
            reader(model, Some(0xa1), None),
            if model == Meb1 {
                Reader::Alternate
            } else {
                Reader::Unknown
            }
        );
    }
    assert_eq!(elite_keys(0xfa), 0x0a);
}
#[test]
fn gestures_preserve_uart_frames_and_drop_bad_or_disabled_messages() {
    let mut decoder = Gestures::new();
    for (i, crc) in [0xbf, 0x92, 0x66, 0xc8, 0x3c].into_iter().enumerate() {
        let id = i as u8 + 1;
        let mut parse = |bytes: [u8; 5], on| bytes.into_iter().find_map(|b| decoder.push(b, on));
        assert_eq!(parse([0x1a, 0, id, 0, crc], false), None);
        assert_eq!(parse([0x1a, 0, id, 0, crc ^ 1], true), None);
        assert_eq!(parse([0x1a, 0, id, 0, crc], true), Some(id));
    }
    assert_eq!(
        [0, 0x1a, 0, 0x1a, 0, 2, 0, 0x92]
            .into_iter()
            .find_map(|b| decoder.push(b, true)),
        Some(2)
    );
}

#[test]
fn elite_keys_stay_down_between_signals() {
    let mut t = EliteTouch::new();
    assert!(!t.due(false), "nothing to read at rest");
    assert!(t.due(true));
    assert_eq!(t.read(Some(0xf2)), Some(2));
    // The line is up again: the key is still down.
    assert!(t.due(false));
    assert_eq!(t.read(Some(2)), Some(2));
    assert!(t.due(true));
    assert_eq!(t.read(Some(0)), Some(0));
    assert!(!t.due(false));
}

#[test]
fn a_failed_elite_touch_read_is_repeated() {
    let mut t = EliteTouch::new();
    assert!(t.due(true));
    assert_eq!(t.read(None), None);
    assert!(t.due(false), "the signal is not lost");
    assert_eq!(t.read(Some(1)), Some(1));
    assert_eq!(t.read(None), None, "a failure is not a release");
    assert!(t.due(false));
    assert_eq!(t.read(Some(0)), Some(0));
}
