//! Conversion and frame regression cases for the two observed SHT4x conventions.
use drv_sensirion::{FrameError, Reading, encode};
use drv_sht4x::Conversion::{MilliUnits, WholePercent};

#[test]
fn signed_temperature_and_rh_resolution() {
    for (t, rh, elite, series4) in [
        (0, 0, (-450, 0), (-450, 0)),
        (1, 1, (-449, 0), (-449, 0)),
        (32768, 32768, (425, 565), (425, 560)),
        (65534, 65534, (1299, 1000), (1299, 1000)),
    ] {
        for (sensor, (temp_decic, rh_permille)) in [(MilliUnits, elite), (WholePercent, series4)] {
            assert_eq!(
                sensor.decode(&encode(t, rh)),
                Ok(Reading {
                    temp_decic,
                    rh_permille
                })
            );
        }
    }
    assert_eq!(
        WholePercent.decode(&encode(65535, 0)),
        Err(FrameError::Invalid)
    );
    assert_eq!(
        WholePercent.decode(&encode(0, 65535)),
        Err(FrameError::Invalid)
    );
    assert_eq!(MilliUnits.delay_ms(), 20);
    assert_eq!(WholePercent.delay_ms(), 10);
}

#[test]
fn rejects_single_bit_errors_in_both_words() {
    for i in 0..48 {
        let mut frame = encode(24000, 30000);
        frame[i / 8] ^= 1 << (i % 8);
        for sensor in [MilliUnits, WholePercent] {
            assert_eq!(sensor.decode(&frame), Err(FrameError::Crc));
        }
    }
}
