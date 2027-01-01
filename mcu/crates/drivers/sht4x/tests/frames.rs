//! The two acquisition constraints are independent of publication precision.
use drv_sensirion::{FrameError, Reading, encode};
use drv_sht4x::{
    Acquisition, AllOnes,
    Publication::{MilliUnits, WholePercent},
    Wait,
};

const TEN: Acquisition = Acquisition {
    wait: Wait::Ms10,
    all_ones: AllOnes::Reject,
};
const TWENTY: Acquisition = Acquisition {
    wait: Wait::Ms20,
    all_ones: AllOnes::Accept,
};

#[test]
fn the_same_validated_words_support_both_publications() {
    for (t, rh, elite, series4) in [
        (0, 0, (-450, 0), (-450, 0)),
        (1, 1, (-449, 0), (-449, 0)),
        (32768, 32768, (425, 565), (425, 560)),
        (65534, 65534, (1299, 1000), (1299, 1000)),
    ] {
        let frame = encode(t, rh);
        let sample = TEN.decode(&frame).unwrap();
        assert_eq!(TWENTY.decode(&frame), Ok(sample));
        for (publication, (temp_decic, rh_permille)) in
            [(MilliUnits, elite), (WholePercent, series4)]
        {
            assert_eq!(
                publication.project(sample),
                Reading {
                    temp_decic,
                    rh_permille
                }
            );
        }
    }
}

#[test]
fn word_validity_does_not_depend_on_the_wait_or_the_projection() {
    for (wait, ms) in [(Wait::Ms10, 10), (Wait::Ms20, 20)] {
        let strict = Acquisition { wait, ..TEN };
        let inclusive = Acquisition { wait, ..TWENTY };
        assert_eq!(strict.delay_ms(), ms);
        assert_eq!(inclusive.delay_ms(), ms);
        for words in [(65535, 0), (0, 65535), (65535, 65535)] {
            let frame = encode(words.0, words.1);
            assert_eq!(strict.decode(&frame), Err(FrameError::Invalid));
            assert!(inclusive.decode(&frame).is_ok());
        }
        let sample = inclusive.decode(&encode(65535, 65535)).unwrap();
        assert_eq!(
            MilliUnits.project(sample),
            Reading {
                temp_decic: 1299,
                rh_permille: 1000
            }
        );
        assert_eq!(
            WholePercent.project(sample),
            Reading {
                temp_decic: 1300,
                rh_permille: 1000
            }
        );
    }
}

#[test]
fn a_single_wrong_bit_is_refused_before_sentinel_checks() {
    for i in 0..48 {
        for mut frame in [encode(24000, 30000), encode(65535, 65535)] {
            frame[i / 8] ^= 1 << (i % 8);
            for sensor in [TEN, TWENTY] {
                assert_eq!(sensor.decode(&frame), Err(FrameError::Crc));
            }
        }
    }
}

#[test]
fn every_raw_word_yields_the_factory_projection_including_negative_boundaries() {
    // All word values occur once on each independent channel.
    for t in 0..=u16::MAX {
        let rh = !t;
        let sample = TWENTY.decode(&encode(t, rh)).unwrap();
        let (t, h) = (i64::from(t), i64::from(rh));
        let expected = [
            (
                MilliUnits,
                ((175_000 * t / 65536) - 45000) / 100,
                ((125_000 * h / 65536) - 6000) / 100,
            ),
            (
                WholePercent,
                (1750 * t - 450 * 65535) / 65535,
                (125 * h / 65535 - 6) * 10,
            ),
        ];
        for (projection, temperature, humidity) in expected {
            let pair = projection.project(sample);
            assert_eq!(i64::from(pair.temp_decic), temperature);
            assert_eq!(i64::from(pair.rh_permille), humidity.clamp(0, 1000));
        }
    }
}

#[test]
fn numeric_domains_include_only_reachable_whole_degrees() {
    assert_eq!(MilliUnits.temperature_c(AllOnes::Accept), (-45, 129));
    assert_eq!(WholePercent.temperature_c(AllOnes::Accept), (-45, 130));
    assert_eq!(MilliUnits.temperature_c(AllOnes::Reject), (-45, 129));
    assert_eq!(WholePercent.temperature_c(AllOnes::Reject), (-45, 129));
}
