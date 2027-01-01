//! Exercise real transaction boundaries with the same yielding adapter as the board.
use drv_sht3x::{Error, FrameError, encode};
use embassy_futures::{block_on, join::join};
use embassy_sync::{blocking_mutex::raw::NoopRawMutex, mutex::Mutex};
use embedded_hal::i2c::{ErrorKind, ErrorType, I2c, Operation};
use purifier_sensors::{
    bus::{BlockingBus, Shared},
    climate::{Climate, Step},
};

struct Fake {
    transfers: Vec<(u8, Vec<u8>)>,
    frame: [u8; 6],
    absent: bool,
    climate_address: u8,
}
impl Default for Fake {
    fn default() -> Self {
        Self {
            transfers: vec![],
            frame: encode(32768, 32768),
            absent: false,
            climate_address: 0x44,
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
                    if addr == self.climate_address {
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
struct NoDelay;
impl embedded_hal_async::delay::DelayNs for NoDelay {
    async fn delay_ns(&mut self, _: u32) {}
}
type Bus = Mutex<NoopRawMutex, BlockingBus<Fake>>;
fn bus() -> Bus {
    Bus::new(BlockingBus(Fake::default()))
}

#[test]
fn fetch_and_read_stay_together_while_the_eeprom_is_read() {
    let bus = bus();
    let mut sensor = Climate::new(drv_sht3x::Sht3x::new());
    let eeprom = drv_ee24::Ee24::new(0x50, GEOMETRY, 32).unwrap();
    let mut buf = [0; 32];
    let mut client = Shared(&bus);
    block_on(async {
        assert_eq!(sensor.step(&bus, &mut NoDelay, || 0).await, Step::Started);
        let (step, load) = join(
            sensor.step(&bus, &mut NoDelay, || 25),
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

#[test]
fn an_outage_is_counted_once_and_a_bad_frame_gives_no_reading() {
    let bus = bus();
    let mut sensor = Climate::new(drv_sht3x::Sht3x::new());
    block_on(async {
        bus.lock().await.0.absent = true;
        for first in [true, false] {
            assert_eq!(
                sensor.step(&bus, &mut NoDelay, || panic!()).await,
                Step::Failure(Error::Bus(ErrorKind::Other), first)
            );
        }
        bus.lock().await.0.absent = false;
        assert_eq!(
            sensor.step(&bus, &mut NoDelay, || panic!()).await,
            Step::Started
        );
        bus.lock().await.0.frame[2] ^= 1;
        assert_eq!(
            sensor.step(&bus, &mut NoDelay, || panic!()).await,
            Step::Failure(Error::Frame(FrameError::Crc), false)
        );
        bus.lock().await.0.frame[2] ^= 1;
        assert!(matches!(
            sensor.step(&bus, &mut NoDelay, || 123).await,
            Step::Sample((123, _))
        ));
        bus.lock().await.0.absent = true;
        assert_eq!(
            sensor.step(&bus, &mut NoDelay, || panic!()).await,
            Step::Failure(Error::Bus(ErrorKind::Other), true)
        );
    });
}

#[test]
fn the_sensor_gets_the_bus_between_two_eeprom_chunks() {
    let bus = bus();
    let mut sensor = Climate::new(drv_sht3x::Sht3x::new());
    let eeprom = drv_ee24::Ee24::new(0x50, GEOMETRY, 64).unwrap();
    let mut buf = [0; 64];
    let mut client = Shared(&bus);
    block_on(async {
        assert_eq!(sensor.step(&bus, &mut NoDelay, || 0).await, Step::Started);
        let (load, step) = join(
            eeprom.load_verified(&mut client, &mut buf),
            sensor.step(&bus, &mut NoDelay, || 25),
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
fn a_failed_read_does_not_refresh_an_older_reading() {
    use core::num::NonZeroU32;
    use purifier_core::{Fresh, Instant};
    let bus = bus();
    let mut sensor = Climate::new(drv_sht3x::Sht3x::new());
    let mut tracker = Fresh::new(NonZeroU32::new(2000).unwrap());
    block_on(async {
        assert_eq!(
            sensor.step(&bus, &mut NoDelay, || panic!()).await,
            Step::Started
        );
        let Step::Sample((received_ms, reading)) = sensor.step(&bus, &mut NoDelay, || 110).await
        else {
            panic!("expected a climate sample");
        };
        tracker.update(Instant::from_millis(received_ms), reading);
        bus.lock().await.0.frame[5] ^= 1;
        assert_eq!(
            sensor.step(&bus, &mut NoDelay, || panic!()).await,
            Step::Failure(Error::Frame(FrameError::Crc), false)
        );
        assert_eq!(tracker.current(Instant::from_millis(2109)), Some(reading));
        assert_eq!(tracker.current(Instant::from_millis(2110)), None);
    });
}

/// A client that comes in while the sensor measures.
struct UseBus<'a>(&'a Bus);
impl embedded_hal_async::delay::DelayNs for UseBus<'_> {
    async fn delay_ns(&mut self, _: u32) {}
    async fn delay_ms(&mut self, ms: u32) {
        assert_eq!(ms, 10);
        self.0.lock().await.0.transfers.push((0x50, vec![]));
    }
}

#[test]
fn a_sensor_that_measures_on_request_leaves_the_bus_to_others_meanwhile() {
    let bus = bus();
    let mut sensor = Climate::new(purifier_sensors::climate::Sht4x::new(
        0x44,
        drv_sht4x::Acquisition {
            wait: drv_sht4x::Wait::Ms10,
            all_ones: drv_sht4x::AllOnes::Reject,
        },
    ));
    block_on(async {
        let step = sensor.step(&bus, &mut UseBus(&bus), || 25).await;
        let Step::Sample((25, sample)) = step else {
            panic!("no sample: {step:?}");
        };
        let reading = drv_sht4x::Publication::WholePercent.project(sample);
        assert_eq!((reading.temp_decic, reading.rh_permille), (425, 560));
        assert_eq!(sample.tenths().rh_permille, 565);
        let transfers = &bus.lock().await.0.transfers;
        assert_eq!(
            *transfers,
            [(0x44, vec![0xfd]), (0x50, vec![]), (0x44, vec![])]
        );
    });
}

#[test]
fn a_sensor_that_measures_on_request_reports_outages_and_bad_frames() {
    let bus = bus();
    let mut sensor = Climate::new(purifier_sensors::climate::Sht4x::new(
        0x44,
        drv_sht4x::Acquisition {
            wait: drv_sht4x::Wait::Ms20,
            all_ones: drv_sht4x::AllOnes::Accept,
        },
    ));
    block_on(async {
        bus.lock().await.0.absent = true;
        for first in [true, false] {
            assert_eq!(
                sensor.step(&bus, &mut NoDelay, || panic!()).await,
                Step::Failure(Error::Bus(ErrorKind::Other), first)
            );
        }
        bus.lock().await.0.absent = false;
        bus.lock().await.0.frame[2] ^= 1;
        assert_eq!(
            sensor.step(&bus, &mut NoDelay, || panic!()).await,
            Step::Failure(Error::Frame(FrameError::Crc), false)
        );
    });
}

#[test]
fn climate_transactions_use_the_selected_address() {
    let bus = bus();
    block_on(async {
        bus.lock().await.0.climate_address = 0x45;
        let mut periodic = Climate::new(drv_sht3x::Sht3x::with_address(0x45));
        assert_eq!(periodic.step(&bus, &mut NoDelay, || 0).await, Step::Started);
        assert!(matches!(
            periodic.step(&bus, &mut NoDelay, || 1).await,
            Step::Sample(_)
        ));
        let mut on_request = Climate::new(purifier_sensors::climate::Sht4x::new(
            0x45,
            drv_sht4x::Acquisition {
                wait: drv_sht4x::Wait::Ms10,
                all_ones: drv_sht4x::AllOnes::Reject,
            },
        ));
        assert!(matches!(
            on_request.step(&bus, &mut NoDelay, || 2).await,
            Step::Sample(_)
        ));
        let bus = bus.lock().await;
        assert_eq!(bus.0.transfers.len(), 5);
        assert!(bus.0.transfers.iter().all(|(address, _)| *address == 0x45));
    });
}

const GEOMETRY: drv_ee24::SerialMemory = drv_ee24::SerialMemory {
    address_bytes: 2,
    capacity: None,
    page_bytes: Some(32),
};
