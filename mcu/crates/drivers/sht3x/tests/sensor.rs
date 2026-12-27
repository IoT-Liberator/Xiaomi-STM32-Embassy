//! The frames of the sensor, and when it is started again.
use drv_sht3x::*;
use embassy_futures::block_on;
use embedded_hal_async::i2c::{ErrorKind, ErrorType, I2c, Operation};
use proptest::prelude::*;

#[test]
fn the_crc_matches_the_example_of_the_data_sheet() {
    assert_eq!(crc8([0xbe, 0xef]), 0x92);
}
#[test]
fn raw_words_convert_at_both_ends_of_the_range() {
    assert_eq!(
        decode(&encode(0, 0)),
        Ok(Reading {
            temp_decic: -450,
            rh_permille: 0
        })
    );
    assert_eq!(
        decode(&encode(65534, 65534)),
        Ok(Reading {
            temp_decic: 1299,
            rh_permille: 999
        })
    );
}
#[test]
fn a_word_of_all_ones_is_no_reading() {
    assert_eq!(decode(&encode(65535, 0)), Err(FrameError::Invalid));
    assert_eq!(decode(&encode(0, 65535)), Err(FrameError::Invalid));
}
proptest! {
    #[test]
    fn any_raw_value_converts_by_the_formula(t in 0u16..65535, rh in 0u16..65535) {
        let r = decode(&encode(t, rh)).unwrap();
        prop_assert_eq!(i32::from(r.temp_decic), i32::from(t) * 1750 / 65535 - 450);
        prop_assert_eq!(u32::from(r.rh_permille), u32::from(rh) * 1000 / 65535);
    }
    #[test]
    fn a_single_wrong_bit_is_refused(t in 0u16..65535, rh in 0u16..65535, bit in 0usize..48) {
        let mut f = encode(t, rh);
        f[bit / 8] ^= 1 << (bit % 8);
        prop_assert_eq!(decode(&f), Err(FrameError::Crc));
    }
}

#[derive(Default)]
struct Bus {
    ops: Vec<(u8, Vec<u8>)>,
    frame: [u8; 6],
    fail: bool,
    fail_read: bool,
}
impl ErrorType for Bus {
    type Error = ErrorKind;
}
impl I2c for Bus {
    async fn transaction(
        &mut self,
        address: u8,
        operations: &mut [Operation<'_>],
    ) -> Result<(), Self::Error> {
        for op in operations {
            match op {
                Operation::Write(bytes) => self.ops.push((address, bytes.to_vec())),
                Operation::Read(bytes) => {
                    if std::mem::take(&mut self.fail_read) {
                        return Err(ErrorKind::Other);
                    }
                    self.ops.push((address, vec![0; bytes.len()]));
                    bytes.copy_from_slice(&self.frame);
                }
            }
        }
        if std::mem::take(&mut self.fail) {
            Err(ErrorKind::Other)
        } else {
            Ok(())
        }
    }
}
fn bus() -> Bus {
    Bus {
        frame: encode(123, 456),
        ..Default::default()
    }
}
fn started(bus: &mut Bus) -> Sht3x {
    let mut sensor = Sht3x::new();
    assert_eq!(block_on(sensor.step(bus)), Ok(None));
    sensor
}
#[test]
fn the_first_step_starts_the_sensor_and_the_next_one_reads_it() {
    let mut bus = bus();
    let mut sensor = started(&mut bus);
    let expected = decode(&bus.frame).unwrap();
    assert_eq!(block_on(sensor.step(&mut bus)), Ok(Some(expected)));
    assert_eq!(
        bus.ops,
        vec![
            (ADDRESS, CMD_START_PERIODIC.to_vec()),
            (ADDRESS, CMD_FETCH.to_vec()),
            (ADDRESS, vec![0; 6])
        ]
    );
}
#[test]
fn three_invalid_frames_in_a_row_start_the_sensor_again() {
    let mut bus = bus();
    let mut sensor = started(&mut bus);
    bus.frame = encode(65535, 0);
    for _ in 0..2 {
        assert_eq!(
            block_on(sensor.step(&mut bus)),
            Err(Error::Frame(FrameError::Invalid))
        );
        assert!(sensor.is_started());
    }
    // A valid one begins the count anew.
    bus.frame = encode(1, 2);
    assert!(block_on(sensor.step(&mut bus)).is_ok());
    bus.frame = encode(65535, 0);
    for _ in 0..3 {
        assert!(block_on(sensor.step(&mut bus)).is_err());
    }
    assert!(!sensor.is_started());
    assert_eq!(block_on(sensor.step(&mut bus)), Ok(None));
}
#[test]
fn a_bus_error_starts_the_sensor_again() {
    let mut bus = bus();
    let mut sensor = started(&mut bus);
    bus.fail = true;
    assert!(matches!(
        block_on(sensor.step(&mut bus)),
        Err(Error::Bus(_))
    ));
    assert!(!sensor.is_started());
    assert_eq!(block_on(sensor.step(&mut bus)), Ok(None));
    bus.fail_read = true;
    assert!(matches!(
        block_on(sensor.step(&mut bus)),
        Err(Error::Bus(_))
    ));
    assert!(!sensor.is_started());
}
