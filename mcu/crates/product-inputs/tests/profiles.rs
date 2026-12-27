//! What each model reads from the frames of its sensors, its filter tag reader and its keys.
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
fn the_low_half_of_byte_29_tells_the_elite_where_the_coarse_index_is() {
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
}
#[test]
fn the_4_and_4_pro_convert_h42_frames_as_the_original_and_only_the_pro_takes_a_coarse_index() {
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
                    coarse: None,
                    pm1: Some(0),
                    pm10: Some(80),
                    display_pm10: Some(80),
                    fan: Some(50),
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
fn a_sensor_change_replaces_the_secondary_measurements_in_the_same_frame() {
    let mut rx = Particles::new(Vb4);
    for (kind, coarse, display_pm10) in [
        (Kind::H44, None, None),
        (Kind::H44, Some(60), None),
        (Kind::H43, None, None),
        (Kind::H44, None, None),
        (Kind::H44, Some(60), None),
        (Kind::H42, None, Some(80)),
        (Kind::H43, None, None),
    ] {
        let sample = feed(&mut rx, frame(kind, 30, 60, 0)).unwrap();
        assert_eq!(sample.coarse.map(|i| i.get()), coarse);
        assert_eq!(sample.display_pm10, display_pm10);
        assert_eq!(sample.pm10, (kind != Kind::H43).then_some(80));
    }
}

#[test]
fn elite_and_smartmi_take_only_whole_h44_frames_and_smartmi_reports_at_least_1() {
    let mut rx = Particles::new(Za1);
    for raw in 0..=1000 {
        assert_eq!(
            feed(&mut rx, frame(Kind::H44, raw, 10, 1)),
            Some(Sample {
                pm25: raw.max(1),
                coarse: None,
                pm1: Some(0),
                pm10: Some(80),
                display_pm10: None,
                fan: None,
            })
        );
    }
    for model in [Meb1, Za1] {
        let mut rx = Particles::new(model);
        for kind in [Kind::H42, Kind::H43] {
            assert_eq!(feed(&mut rx, frame(kind, 22, 10, 1)), None);
        }
    }
}

#[test]
fn the_four_strict_receivers_reject_a_nonzero_high_length_byte_then_recover() {
    for model in [Meb1, Mb5, Vb4, Za1] {
        let mut rx = Particles::new(model);
        let mut f = frame(Kind::H44, 22, 10, 1);
        f[31] ^= 1;
        assert_eq!(feed(&mut rx, f), None);
        f[2] = 1;
        let sum = f[..30].iter().map(|&v| u16::from(v)).sum::<u16>();
        f[30..].copy_from_slice(&sum.to_be_bytes());
        // The shared decoder used directly on 3H accepts this same frame.
        assert!(drv_pms::decode(&f).is_some());
        assert_eq!(feed(&mut rx, f), None, "{model:?}");
        assert_eq!(rx.kind(), None);
        assert_eq!(feed(&mut rx, frame(Kind::H44, 22, 10, 1)).unwrap().pm25, 22);
    }
}
#[test]
fn each_model_has_its_climate_sensor_delay_and_rounding() {
    for (model, delay, rh) in [(Meb1, 20, 565), (Mb5, 10, 560), (Vb4, 10, 560)] {
        let sensor = on_request_climate(model).unwrap();
        assert_eq!(sensor.delay_ms(), delay);
        let mut f = drv_sensirion::encode(32768, 32768);
        let sample = sensor.decode(&f).unwrap();
        assert_eq!((sample.temp_decic, sample.rh_permille), (425, rh));
        for idx in [2, 5] {
            f[idx] ^= 1;
            assert_eq!(sensor.decode(&f), Err(FrameError::Crc));
            f[idx] ^= 1;
        }
    }
    for model in [Mb3, Za1] {
        assert_eq!(on_request_climate(model), None);
    }
}
#[test]
fn only_the_elite_may_have_the_alternate_reader() {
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
}

#[test]
fn the_elite_has_four_touch_keys() {
    assert_eq!(elite_keys(0xfa), 0x0a);
}
#[test]
fn a_gesture_needs_a_whole_correct_frame_while_gestures_are_on() {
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

/// An answer of an H43 sensor with this command and data.
fn answer(cmd: u8, data: &[u8]) -> Vec<u8> {
    let mut f = vec![0x16, data.len() as u8 + 1, cmd];
    f.extend(data);
    let sum = f.iter().fold(0u8, |a, b| a.wrapping_add(*b));
    f.push(sum.wrapping_neg());
    f
}

#[test]
fn an_h43_sensor_is_asked_once_and_its_calibration_taken_out() {
    for model in [Mb5, Vb4] {
        let mut rx = Particles::new(model);
        assert_eq!((rx.kind(), rx.line(0)), (None, Line::default()));
        let v = feed(&mut rx, frame(Kind::H43, 2300, 0, 0)).unwrap();
        assert_eq!((v.pm25, v.pm1, v.pm10, v.fan), (2300, None, None, None));
        let hold = |hold, send| Line { hold, send };
        assert_eq!(rx.line(10), hold(Some(true), Some([0x11, 1, 0x1E, 0xD0])));
        assert_eq!(rx.line(15), hold(Some(true), None));
        assert!(
            answer(0x1E, b"PM V3")
                .into_iter()
                .all(|b| rx.push(b).is_none())
        );
        assert_eq!(rx.line(20), hold(Some(true), Some([0x11, 1, 0x1F, 0xCF])));
        // No answer: the next question after half a second.
        assert_eq!(rx.line(519), hold(Some(true), None));
        assert_eq!(rx.line(520), hold(Some(true), Some([0x11, 1, 7, 0xE7])));
        assert!(answer(7, &[115]).into_iter().all(|b| rx.push(b).is_none()));
        assert_eq!(rx.line(600), hold(Some(false), None));
        assert_eq!(rx.line(1699), hold(Some(false), None));
        assert_eq!(rx.line(1700), Line::default());
        assert_eq!(
            feed(&mut rx, frame(Kind::H43, 2300, 0, 0)).unwrap().pm25,
            2000
        );
        assert_eq!((rx.serial(), rx.line(1750)), (None, Line::default()));
        // Another sensor: three frames in a row, then what was known goes.
        for _ in 0..3 {
            assert_eq!(rx.kind(), Some(Kind::H43));
            feed(&mut rx, frame(Kind::H44, 9, 0, 0)).unwrap();
        }
        assert_eq!(
            (rx.kind(), rx.line(1800)),
            (Some(Kind::H44), Line::default())
        );
        for _ in 0..3 {
            feed(&mut rx, frame(Kind::H43, 2300, 0, 0)).unwrap();
        }
        assert!(rx.line(1900).send.is_some());
    }
}

#[test]
fn elite_and_smartmi_know_one_kind_and_ask_nothing() {
    for model in [Meb1, Za1] {
        let mut rx = Particles::new(model);
        for kind in [Kind::H43, Kind::H42, Kind::H43, Kind::H43] {
            assert!(feed(&mut rx, frame(kind, 9, 0, 0)).is_none());
        }
        assert_eq!((rx.kind(), rx.line(0)), (None, Line::default()));
        let v = feed(&mut rx, frame(Kind::H44, 9, 0, 0)).unwrap();
        assert_eq!((v.pm1, v.pm10, v.fan), (Some(0), Some(80), None));
        assert_eq!(rx.kind(), Some(Kind::H44));
    }
}
