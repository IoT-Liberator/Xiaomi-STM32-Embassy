//! Exercise the real synchroniser and the EEPROM driver with a synthetic schema.
use drv_ee24::{Ee24, LoadError};
use embassy_futures::block_on;
use embedded_hal_async::{
    delay::DelayNs,
    i2c::{ErrorKind, ErrorType, I2c, Operation},
};
use purifier_sensors::storage::{Codec, Field, Storage, Sync};

struct Layout;
impl Codec for Layout {
    fn recognises(&self, image: &[u8]) -> bool {
        image.len() == 64 && image[63] == 0x55
    }
    fn field(&self, index: usize) -> Option<Field> {
        let (name, address, width, writable) = match index {
            0 => ("flag", 1, 1, true),
            1 => ("time", 4, 4, true),
            2 => ("record", 32, 20, true),
            3 => ("model", 12, 4, false),
            _ => return None,
        };
        Some(Field {
            name,
            address,
            width,
            writable,
        })
    }
}
type Settings = Storage<Layout, 4>;
fn settings() -> Settings {
    Storage::new(Ee24::new(0x50, 64).unwrap(), Layout)
}

struct Fake {
    image: [u8; 64],
    writes: Vec<(usize, usize)>,
    reads: usize,
    corrupt_after: usize,
}
impl Default for Fake {
    fn default() -> Self {
        Self {
            image: [0x55; 64],
            writes: Vec::new(),
            reads: 0,
            corrupt_after: usize::MAX,
        }
    }
}
impl ErrorType for Fake {
    type Error = ErrorKind;
}
impl I2c for Fake {
    async fn transaction(&mut self, addr: u8, ops: &mut [Operation<'_>]) -> Result<(), ErrorKind> {
        assert_eq!(addr, 0x50);
        match *ops {
            [Operation::Write(&[hi, lo]), Operation::Read(ref mut out)] => {
                let pos = usize::from(u16::from_be_bytes([hi, lo]));
                out.copy_from_slice(&self.image[pos..pos + out.len()]);
                self.reads += 1;
                if self.reads > self.corrupt_after {
                    out[0] ^= 1;
                }
            }
            [Operation::Write(&[hi, lo, ref data @ ..])] => {
                let pos = usize::from(u16::from_be_bytes([hi, lo]));
                self.writes.push((pos, data.len()));
                self.image[pos..pos + data.len()].copy_from_slice(data);
            }
            _ => panic!("unexpected EEPROM transaction"),
        }
        Ok(())
    }
}
struct Delay<F>(F);
impl<F: FnMut()> DelayNs for Delay<F> {
    async fn delay_ns(&mut self, _ns: u32) {
        (self.0)()
    }
}

#[test]
fn one_four_twenty_preserve_neighbors_and_boot_image() {
    block_on(async {
        let storage = settings();
        let mut bus = Fake::default();
        let mut backup = [0; 64];
        let mut delay = Delay(|| {});
        assert_eq!(storage.load(&mut bus, &mut backup).await, Ok(true));
        assert_eq!(storage.value(1), Some(0x5555_5555));
        assert_eq!(storage.value(2), None);
        assert!(!storage.want(0, 256));
        assert!(!storage.want(2, 2));
        assert!(!storage.add(3, 1));
        assert!(!storage.want(3, 4));
        assert_eq!(storage.value(3), Some(0x5555_5555));
        assert!(storage.want(0, 0x5a));
        assert!(storage.want(1, 0x1234_5678));
        let mut saved = vec![];
        storage
            .flush(&mut bus, &mut delay, |name, outcome| {
                saved.push((name, outcome))
            })
            .await;
        assert_eq!(
            saved,
            [
                ("flag", Sync::Saved(0x5a)),
                ("time", Sync::Saved(0x1234_5678))
            ]
        );
        assert!(!storage.save_record(&mut bus, &mut delay, 2, &[8; 19]).await);
        assert!(storage.save_record(&mut bus, &mut delay, 2, &[8; 20]).await);
        assert_eq!(bus.writes, [(1, 1), (4, 4), (32, 20)]);
        let mut expected = [0x55; 64];
        expected[1] = 0x5a;
        expected[4..8].copy_from_slice(&[0x78, 0x56, 0x34, 0x12]);
        expected[32..52].fill(8);
        assert_eq!(bus.image, expected);
        assert_eq!(backup, [0x55; 64]);
        storage
            .flush(&mut bus, &mut delay, |_, _| {
                panic!("clean fields were saved again")
            })
            .await;
        assert!(storage.add(0, 200));
        assert_eq!(storage.value(0), Some(255));
        // A word that was never written counts on from -1.
        assert!(storage.want(1, u32::MAX));
        assert!(storage.add(1, 20));
        assert_eq!(storage.value(1), Some(19));
    })
}

#[test]
fn verified_unknown_and_unverified_images_cannot_be_written() {
    block_on(async {
        for mismatch in [false, true] {
            let storage = settings();
            let mut bus = Fake::default();
            let mut delay = Delay(|| {});
            if mismatch {
                bus.corrupt_after = 4;
            } else {
                bus.image[63] = 0;
            }
            let mut backup = [0; 64];
            let loaded = storage.load(&mut bus, &mut backup).await;
            if mismatch {
                assert_eq!(loaded, Err(LoadError::Mismatch { offset: 0 }));
            } else {
                assert_eq!(loaded, Ok(false));
            }
            assert_eq!(backup, bus.image);
            assert!(storage.want(1, 12));
            assert_eq!(storage.value(1), None);
            let mut held = None;
            storage
                .flush(&mut bus, &mut delay, |_, report| held = Some(report))
                .await;
            assert_eq!(held, Some(Sync::Held));
            assert!(!storage.save_record(&mut bus, &mut delay, 2, &[9; 20]).await);
            assert!(bus.writes.is_empty());
        }
    })
}

#[test]
fn bad_readback_stays_dirty_and_an_interleaved_target_survives() {
    block_on(async {
        let storage = settings();
        let mut bus = Fake::default();
        assert_eq!(storage.load(&mut bus, &mut [0; 64]).await, Ok(true));
        assert!(storage.want(0, 1));
        bus.corrupt_after = bus.reads;
        let mut events = vec![];
        storage
            .flush(&mut bus, &mut Delay(|| {}), |_, outcome| {
                events.push(outcome)
            })
            .await;
        assert_eq!(events, [Sync::Failed]);
        assert_eq!(bus.writes, [(1, 1); 3]);
        assert!(
            !storage
                .save_record(&mut bus, &mut Delay(|| {}), 2, &[9; 20])
                .await
        );
        bus.corrupt_after = usize::MAX;
        storage
            .flush(
                &mut bus,
                &mut Delay(|| {
                    assert!(storage.want(0, 2));
                }),
                |_, outcome| events.push(outcome),
            )
            .await;
        assert_eq!(bus.image[1], 1);
        assert_eq!(storage.value(0), Some(2));
        storage
            .flush(&mut bus, &mut Delay(|| {}), |_, outcome| {
                events.push(outcome)
            })
            .await;
        assert_eq!(events, [Sync::Failed, Sync::Saved(1), Sync::Saved(2)]);
        assert_eq!(bus.image[1], 2);
    })
}
