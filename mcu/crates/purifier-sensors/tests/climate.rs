//! Exercise real transaction boundaries with the same yielding adapter as the board.
use drv_sht3x::{Error, FrameError, encode};
use drv_sht4x::Conversion;
use embassy_futures::{block_on, join::join};
use embassy_sync::{blocking_mutex::raw::NoopRawMutex, mutex::Mutex};
use embedded_hal::i2c::{ErrorKind, ErrorType, I2c, Operation};
use embedded_hal_async::delay::DelayNs;
use purifier_sensors::{
    bus::{BlockingBus, Shared},
    climate::{Climate, Step},
};

struct Fake {
    transfers: Vec<(u8, Vec<u8>)>,
    frame: [u8; 6],
    absent: bool,
}
impl Default for Fake {
    fn default() -> Self {
        Self {
            transfers: vec![],
            frame: encode(32768, 32768),
            absent: false,
        }
    }
}
impl ErrorType for Fake {
    type Error = ErrorKind;
}
impl I2c for Fake {
    fn transaction(&mut self, addr: u8, ops: &mut [Operation<'_>]) -> Result<(), ErrorKind> {
        if self.absent {
            return Err(ErrorKind::Other);
        }
        for op in ops {
            match op {
                Operation::Write(data) => self.transfers.push((addr, data.to_vec())),
                Operation::Read(data) => {
                    self.transfers.push((addr, vec![]));
                    if addr == 0x44 {
                        data.copy_from_slice(&self.frame);
                    } else {
                        data.fill(0x55);
                    }
                }
            }
        }
        Ok(())
    }
}
type Bus = Mutex<NoopRawMutex, BlockingBus<Fake>>;
fn bus() -> Bus {
    Bus::new(BlockingBus(Fake::default()))
}

#[test]
fn fetch_and_read_stay_together_while_eeprom_chunks_yield() {
    let bus = bus();
    let mut sensor = Climate::default();
    let eeprom = drv_ee24::Ee24::new(0x50, 32).unwrap();
    let mut buf = [0; 32];
    let mut client = Shared(&bus);
    block_on(async {
        assert_eq!(sensor.periodic(&bus, || 0).await, Step::Started);
        let (step, load) = join(
            sensor.periodic(&bus, || 25),
            eeprom.load_verified(&mut client, &mut buf),
        )
        .await;
        assert!(matches!(step, Step::Sample((25, _))));
        load.unwrap();
        assert_eq!(buf, [0x55; 32]);
        let guard = bus.lock().await;
        let transfers = &guard.0.transfers;
        assert_eq!(transfers[0], (0x44, vec![0x21, 0x26]));
        assert_eq!(transfers[1], (0x44, vec![0xe0, 0]));
        assert_eq!(transfers[2], (0x44, vec![]));
        assert_eq!(transfers[3], (0x50, vec![0, 0]));
        assert_eq!(transfers[5], (0x50, vec![0, 16]));
    });
}

struct Window<'a>(&'a Bus);
impl DelayNs for Window<'_> {
    async fn delay_ns(&mut self, ns: u32) {
        assert_eq!(ns, 10_000_000);
        assert!(self.0.try_lock().is_ok());
        let mut buf = [0; 16];
        drv_ee24::Ee24::new(0x50, 32)
            .unwrap()
            .read(&mut Shared(self.0), 0, &mut buf)
            .await
            .unwrap();
    }
}

#[test]
fn conversion_window_is_available_to_another_client() {
    let bus = bus();
    let mut sensor = Climate::default();
    block_on(async {
        let result = sensor
            .single(&bus, Conversion::WholePercent, &mut Window(&bus), || 42)
            .await;
        assert!(matches!(result, Step::Sample((42, _))));
        assert_eq!(
            bus.lock().await.0.transfers,
            [
                (0x44, vec![0xfd]),
                (0x50, vec![0, 0]),
                (0x50, vec![]),
                (0x44, vec![])
            ]
        );
    });
}

#[test]
fn one_counter_increment_per_outage_and_no_timestamp_for_invalid_frames() {
    let bus = bus();
    let mut sensor = Climate::default();
    block_on(async {
        bus.lock().await.0.absent = true;
        for first in [true, false] {
            assert_eq!(
                sensor.periodic(&bus, || panic!()).await,
                Step::Failure(Error::Bus(ErrorKind::Other), first)
            );
        }
        bus.lock().await.0.absent = false;
        assert_eq!(sensor.periodic(&bus, || panic!()).await, Step::Started);
        bus.lock().await.0.frame[2] ^= 1;
        assert_eq!(
            sensor.periodic(&bus, || panic!()).await,
            Step::Failure(Error::Frame(FrameError::Crc), false)
        );
        bus.lock().await.0.frame[2] ^= 1;
        assert!(matches!(
            sensor.periodic(&bus, || 123).await,
            Step::Sample((123, _))
        ));
        bus.lock().await.0.absent = true;
        assert_eq!(
            sensor.periodic(&bus, || panic!()).await,
            Step::Failure(Error::Bus(ErrorKind::Other), true)
        );
    });
}

#[test]
fn sensor_is_not_starved_when_load_is_polled_first() {
    let bus = bus();
    let mut sensor = Climate::default();
    let eeprom = drv_ee24::Ee24::new(0x50, 64).unwrap();
    let mut buf = [0; 64];
    let mut client = Shared(&bus);
    block_on(async {
        assert_eq!(sensor.periodic(&bus, || 0).await, Step::Started);
        let (load, step) = join(
            eeprom.load_verified(&mut client, &mut buf),
            sensor.periodic(&bus, || 25),
        )
        .await;
        load.unwrap();
        assert!(matches!(step, Step::Sample((25, _))));
        let guard = bus.lock().await;
        let transfers = &guard.0.transfers;
        assert_eq!(transfers[1], (0x50, vec![0, 0]));
        assert_eq!(transfers[3], (0x44, vec![0xe0, 0]));
        assert_eq!(transfers[4], (0x44, vec![]));
        assert_eq!(transfers[5], (0x50, vec![0, 16]));
    });
}

#[test]
fn failed_read_cannot_refresh_an_older_climate_sample() {
    use core::num::NonZeroU32;
    use purifier_core::{Fresh, Instant};
    let bus = bus();
    let mut sensor = Climate::default();
    let mut tracker = Fresh::new(NonZeroU32::new(2000).unwrap());
    block_on(async {
        assert_eq!(sensor.periodic(&bus, || panic!()).await, Step::Started);
        let Step::Sample((received_ms, reading)) = sensor.periodic(&bus, || 110).await else {
            panic!("expected a climate sample");
        };
        tracker.update(Instant::from_millis(received_ms), reading);
        bus.lock().await.0.frame[5] ^= 1;
        assert_eq!(
            sensor.periodic(&bus, || panic!()).await,
            Step::Failure(Error::Frame(FrameError::Crc), false)
        );
        assert_eq!(tracker.current(Instant::from_millis(2109)), Some(reading));
        assert_eq!(tracker.current(Instant::from_millis(2110)), None);
    });
}
