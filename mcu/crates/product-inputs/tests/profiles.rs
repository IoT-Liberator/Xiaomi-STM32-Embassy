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
// Feed the production parser and only project the validated sample here.
struct Particles {
    model: Model,
    driver: drv_pms::Driver,
    now: u64,
}
impl Particles {
    fn new(model: Model) -> Self {
        Self {
            model,
            driver: drv_pms::Driver::new(drv_pms::LengthCheck::BothBytes, None),
            now: 0,
        }
    }
    fn push(&mut self, byte: u8) -> Option<Sample> {
        self.driver
            .push(self.now, byte)
            .map(|s| Sample::from_measurement(self.model, s))
    }
    fn line(&mut self, now: u64) -> drv_pms::Line {
        self.now = now;
        let line = self.driver.poll(now);
        if line.send.is_some() {
            self.driver.transmitted(now, true);
        }
        line
    }
}
fn feed(rx: &mut Particles, bytes: [u8; 32]) -> Option<Sample> {
    bytes.into_iter().find_map(|b| rx.push(b))
}
#[test]
fn every_profile_takes_the_h44_index_from_the_frame_layout() {
    for model in [Mb3, Meb1, Mb5, Vb4, Za1] {
        let mut rx = Particles::new(model);
        for (flag, index) in [(0, 8), (1, 39), (2, 8), (0xf1, 39)] {
            let v = feed(&mut rx, frame(Kind::H44, 20, 8, flag)).unwrap();
            assert_eq!((v.pm25, v.coarse.unwrap().get()), (20, index), "{model:?}");
        }
        for raw in [0u16, 1, 8, 41, 100, 101, 200] {
            let v = feed(&mut rx, frame(Kind::H44, 20, raw, 0)).unwrap();
            assert_eq!(
                v.coarse.unwrap().get(),
                raw.clamp(1, 100) as u8,
                "{model:?}"
            );
        }
    }
}

#[test]
fn elite_preserves_its_h44_pm25_limits() {
    let mut rx = Particles::new(Meb1);
    for (raw, expected) in [(0, 1), (600, 600), (601, 600), (65535, 600)] {
        assert_eq!(
            feed(&mut rx, frame(Kind::H44, raw, 8, 1)).unwrap().pm25,
            expected
        );
    }
    // Clamping before subtraction would turn a 30-unit gap into 80.
    let mut words = [0; 13];
    words[1] = 650;
    words[2] = 680;
    words[12] = 1;
    let v = feed(&mut rx, encode(Reading::from_words(Kind::H44, words))).unwrap();
    assert_eq!((v.pm25, v.coarse.unwrap().get()), (600, 19));
}
#[test]
fn all_profiles_calibrate_h42_pm25_and_keep_its_physical_pm10() {
    for raw in 0..=u16::MAX {
        let expected = match raw {
            0 | 1 => 0,
            1000.. => 999,
            _ => ((1.0 / (0.62 / f64::from(raw) - 0.0003)) * 0.38) as u16,
        };
        assert_eq!(stock_h42(raw), expected, "raw {raw}");
    }
    for model in [Mb3, Meb1, Mb5, Vb4, Za1] {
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
                feed(&mut rx, frame(Kind::H42, raw, 50, 0)).unwrap(),
                Sample {
                    pm25: if model == Mb3 && raw == 1 {
                        1
                    } else if model == Mb3 {
                        pm.min(999)
                    } else {
                        pm
                    },
                    coarse: None,
                    pm1: Some(0),
                    pm10: Some(80),
                    display_pm10: Some(80),
                    fan: Some(50),
                },
                "{model:?}"
            );
        }
    }
}
#[test]
fn a_sensor_change_replaces_the_secondary_measurements_in_the_same_frame() {
    for model in [Mb3, Meb1, Mb5, Vb4, Za1] {
        let mut rx = Particles::new(model);
        for (kind, coarse, display_pm10) in [
            (Kind::H44, Some(60), None),
            (Kind::H43, None, None),
            (Kind::H44, Some(60), None),
            (Kind::H42, None, Some(80)),
            (Kind::H43, None, None),
        ] {
            let sample = feed(&mut rx, frame(kind, 30, 60, 0)).unwrap();
            assert_eq!(rx.driver.kind(), Some(kind), "{model:?}");
            assert_eq!(sample.coarse.map(|i| i.get()), coarse, "{model:?}");
            assert_eq!(sample.display_pm10, display_pm10, "{model:?}");
            assert_eq!(sample.pm10, (kind != Kind::H43).then_some(80), "{model:?}");
            assert_eq!(sample.fan, (kind == Kind::H42).then_some(60), "{model:?}");
        }
    }
}

#[test]
fn smartmi_preserves_its_h44_pm25_floor() {
    let mut rx = Particles::new(Za1);
    for raw in 0..=1000 {
        assert_eq!(
            feed(&mut rx, frame(Kind::H44, raw, 10, 0)),
            Some(Sample {
                pm25: raw.max(1),
                coarse: Some(drv_pms::CoarseIndex::from_raw(10)),
                pm1: Some(0),
                pm10: Some(80),
                display_pm10: None,
                fan: None,
            })
        );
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
        assert_eq!(rx.driver.kind(), None);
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
fn a_receive_error_discards_an_incomplete_h43_identity_answer() {
    let mut rx = Particles::new(Mb5);
    feed(&mut rx, frame(Kind::H43, 30, 0, 0)).unwrap();
    let serial = answer(0x1F, &[0, 1, 0, 2, 0, 3, 0, 4, 0, 5]);
    assert_eq!(rx.line(0).send, Some(&[0x11, 1, 0x1E, 0xD0][..]));
    for byte in answer(0x1E, b"PM V3.01.1.01") {
        assert_eq!(rx.push(byte), None);
    }
    assert_eq!(rx.line(1).send, Some(&[0x11, 1, 0x1F, 0xCF][..]));
    for &byte in &serial[..5] {
        assert_eq!(rx.push(byte), None);
    }
    rx.driver.uart_error();
    for &byte in &serial[5..] {
        assert_eq!(rx.push(byte), None);
    }
    assert_eq!(rx.driver.identity().serial, None);
    assert_eq!(rx.line(2).send, None);
    for byte in serial {
        assert_eq!(rx.push(byte), None);
    }
    assert_eq!(rx.driver.identity().serial, Some([1, 2, 3, 4, 5]));
    assert_eq!(rx.line(3).send, Some(&[0x11, 1, 7, 0xE7][..]));
}

#[test]
fn the_same_cubic_exchange_applies_to_every_oled_profile() {
    for model in [Mb3, Meb1, Mb5, Vb4, Za1] {
        let mut rx = Particles::new(model);
        let first = feed(&mut rx, frame(Kind::H43, 2300, 0, 0)).unwrap();
        assert_eq!(
            (first.pm25, first.pm1, first.pm10, first.fan),
            (2300, None, None, None)
        );
        for (now, cmd, data) in [
            (0, 0x1e, &b"PM V3.01.1.01"[..]),
            (20, 0x1f, &[0, 1, 0, 2, 0, 3, 0, 4, 0, 5]),
            (40, 7, &[115]),
        ] {
            let tx = rx.line(now).send.unwrap();
            assert_eq!(tx[2], cmd);
            assert!(answer(cmd, data).into_iter().all(|b| rx.push(b).is_none()));
        }
        assert_eq!(
            rx.line(60).send,
            Some(&[0x43, 0x4d, 0xe4, 0, 1, 1, 0x75][..])
        );
        assert_eq!(
            feed(&mut rx, frame(Kind::H43, 2300, 0, 0)).unwrap().pm25,
            2000
        );
        assert_eq!(rx.driver.identity().serial, Some([1, 2, 3, 4, 5]));
        for _ in 0..3 {
            feed(&mut rx, frame(Kind::H44, 9, 0, 0)).unwrap();
            assert_eq!(rx.driver.identity().serial, None);
        }
        for now in [1801, 1802] {
            assert_eq!(
                feed(&mut rx, frame(Kind::H43, 2300, 0, 0)).unwrap().pm25,
                2300
            );
            assert_eq!(rx.line(now).send, None);
        }
        feed(&mut rx, frame(Kind::H43, 2300, 0, 0)).unwrap();
        assert!(rx.line(1900).send.is_some());
    }
}

#[test]
fn passive_h43_continues_to_supply_raw_pm25_while_identity_answers_are_missing() {
    for model in [Mb3, Meb1, Mb5, Vb4, Za1] {
        let mut rx = Particles::new(model);
        for at in [0, 500, 1000, 1500, 2600, 10000] {
            assert_eq!(
                feed(&mut rx, frame(Kind::H43, 2300, 0, 0)).unwrap().pm25,
                2300
            );
            assert_eq!(rx.line(at).send.is_some(), at <= 1500);
            assert_eq!(rx.driver.identity().serial, None);
        }
    }
}

#[test]
fn a_status_fault_cannot_replace_the_latest_sensor_or_start_identification() {
    for model in [Mb3, Meb1, Mb5, Vb4, Za1] {
        let mut rx = Particles::new(model);
        feed(&mut rx, frame(Kind::H44, 20, 8, 1)).unwrap();
        for kind in [Kind::H42, Kind::H43] {
            for _ in 0..3 {
                assert_eq!(feed(&mut rx, frame(kind, 200, 80, 1)), None);
            }
            assert_eq!(rx.driver.kind(), Some(Kind::H44));
            assert_eq!(rx.line(100).send, None);
        }
    }
}
