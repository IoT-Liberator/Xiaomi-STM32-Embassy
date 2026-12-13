//! Host tests for the sensor.
use drv_sht3x::*;
use proptest::prelude::*;

#[test]
fn examples() {
    assert_eq!(crc8([0xbe, 0xef]), 0x92);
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
    assert_eq!(decode(&encode(65535, 0)), Err(FrameError::Invalid));
    assert_eq!(decode(&encode(0, 65535)), Err(FrameError::Invalid));
}
proptest! {
    #[test]
    fn round_trip(t in 0u16..65535, rh in 0u16..65535) {
        let r = decode(&encode(t, rh)).unwrap();
        prop_assert_eq!(i32::from(r.temp_decic), i32::from(t) * 1750 / 65535 - 450);
        prop_assert_eq!(u32::from(r.rh_permille), u32::from(rh) * 1000 / 65535);
    }
    #[cfg(not(feature = "mutant-crc-ignored"))]
    #[test]
    fn single_bit_is_rejected(t in 0u16..65535, rh in 0u16..65535, bit in 0usize..48) {
        let mut f = encode(t, rh);
        f[bit / 8] ^= 1 << (bit % 8);
        prop_assert_eq!(decode(&f), Err(FrameError::Crc));
    }
}

use embedded_hal_async::i2c::{ErrorKind, ErrorType, I2c, Operation};
use std::{
    future::Future,
    task::{Context, Poll, Waker},
};
fn block_on<F: Future>(future: F) -> F::Output {
    let waker = Waker::noop();
    let mut cx = Context::from_waker(waker);
    let mut future = std::pin::pin!(future);
    loop {
        if let Poll::Ready(result) = future.as_mut().poll(&mut cx) {
            return result;
        }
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
#[test]
fn sequencing_and_recovery() {
    let mut bus = Bus {
        frame: encode(123, 456),
        ..Default::default()
    };
    let mut sensor = Sht3x::new();
    assert_eq!(block_on(sensor.step(&mut bus)), Ok(None));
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
    #[cfg(not(feature = "mutant-no-restart"))]
    {
        bus.frame = encode(65535, 0);
        for _ in 0..2 {
            assert_eq!(
                block_on(sensor.step(&mut bus)),
                Err(Error::Frame(FrameError::Invalid))
            );
            assert!(sensor.is_started());
        }
        bus.frame = encode(1, 2);
        assert!(block_on(sensor.step(&mut bus)).is_ok());
        bus.frame = encode(65535, 0);
        for _ in 0..3 {
            assert!(block_on(sensor.step(&mut bus)).is_err());
        }
        assert!(!sensor.is_started());
        assert_eq!(block_on(sensor.step(&mut bus)), Ok(None));
    }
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
