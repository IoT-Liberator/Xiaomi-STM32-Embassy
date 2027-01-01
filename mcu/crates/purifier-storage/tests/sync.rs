//! Exercise the real synchroniser and the EEPROM driver with a synthetic schema.
use drv_ee24::{Ee24, LoadError};
use embassy_futures::block_on;
use embedded_hal_async::{
    delay::DelayNs,
    i2c::{ErrorKind, ErrorType, I2c, Operation},
};
use purifier_storage::{Codec, Field, Storage, Sync};

struct Layout;
impl Codec for Layout {
    fn recognises(&self, image: &[u8]) -> bool {
        image.len() == 64 && image[63] == 0x55
    }
    fn field(&self, index: usize) -> Option<Field> {
        let (address, width, writable) = match index {
            0 => (1, 1, true),
            1 => (4, 4, true),
            2 => (32, 20, true),
            3 => (12, 4, false),
            _ => return None,
        };
        Some(Field {
            address,
            width,
            writable,
        })
    }
}
type Settings = Storage<Layout, 4>;
fn settings() -> Settings {
    Storage::new(Ee24::new(0x50, GEOMETRY, 64).unwrap(), Layout)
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
fn writes_of_1_and_4_bytes_leave_their_neighbours_and_the_first_image_alone() {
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
            .flush(&mut bus, &mut delay, |index, outcome| {
                saved.push((index, outcome))
            })
            .await;
        assert_eq!(
            saved,
            [(0, Sync::Saved(0x5a)), (1, Sync::Saved(0x1234_5678))]
        );
        assert_eq!(bus.writes, [(1, 1), (4, 4)]);
        let mut expected = [0x55; 64];
        expected[1] = 0x5a;
        expected[4..8].copy_from_slice(&[0x78, 0x56, 0x34, 0x12]);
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
fn an_unknown_or_unverified_image_is_never_written() {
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
            assert!(bus.writes.is_empty());
        }
    })
}

#[test]
fn a_failed_write_is_tried_again_and_a_newer_value_is_not_lost() {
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

#[test]
fn returning_to_the_previous_value_after_failed_readback_repairs_the_cell() {
    block_on(async {
        let storage = settings();
        let mut bus = Fake::default();
        let mut image = [0; 64];
        storage.load(&mut bus, &mut image).await.unwrap();
        let mut cursor = 0..4;
        image[1] = 1;
        image[4] = 22;
        storage.stage(&image);
        bus.corrupt_after = bus.reads;
        assert_eq!(
            storage
                .flush_next(&mut cursor, &mut bus, &mut Delay(|| {}))
                .await,
            Some((0, Sync::Failed))
        );
        assert_eq!(bus.image[1], 1);
        // The user undoes the setting before we can read it back.
        image[1] = 0x55;
        storage.stage(&image);
        bus.corrupt_after = usize::MAX;
        assert_eq!(
            storage
                .flush_next(&mut cursor, &mut bus, &mut Delay(|| {}))
                .await,
            Some((1, Sync::Saved(0x5555_5516)))
        );
        assert_eq!(bus.image[4], 22);
        assert!(
            storage
                .flush_next(&mut cursor, &mut bus, &mut Delay(|| {}))
                .await
                .is_none()
        );
        assert_eq!(
            storage
                .flush_next(&mut (0..4), &mut bus, &mut Delay(|| {}))
                .await,
            Some((0, Sync::Saved(0x55)))
        );
        assert_eq!(bus.image, image);
    })
}

#[test]
fn a_changed_word_in_a_record_programs_the_six_words_together() {
    // Mirrors Smartmi's gas record. The final physical word precedes
    // the others in the logical slot table.
    struct Group;
    impl Codec for Group {
        fn recognises(&self, image: &[u8]) -> bool {
            image.len() == 64
        }
        fn record(&self, _: usize) -> Option<&'static [usize]> {
            Some(&[1, 2, 3, 4, 5, 0])
        }
        fn field(&self, index: usize) -> Option<Field> {
            Some(Field {
                address: *[52, 32, 36, 40, 44, 48].get(index)?,
                width: 4,
                writable: true,
            })
        }
    }
    block_on(async {
        let storage: Storage<Group, 6> =
            Storage::new(Ee24::new(0x50, GEOMETRY, 64).unwrap(), Group);
        let mut bus = Fake::default();
        let mut image = [0; 64];
        storage.load(&mut bus, &mut image).await.unwrap();
        image[54] = 0xff;
        storage.stage(&image);
        let mut cursor = 0..6;
        assert!(
            storage
                .flush_next(&mut cursor, &mut bus, &mut Delay(|| {}))
                .await
                .is_some()
        );
        assert!(
            storage
                .flush_next(&mut cursor, &mut bus, &mut Delay(|| {}))
                .await
                .is_none()
        );
        assert_eq!(bus.image, image);
        assert_eq!(bus.writes, [(32, 24)]);
    });
}

const GEOMETRY: drv_ee24::SerialMemory = drv_ee24::SerialMemory {
    address_bytes: 2,
    capacity: None,
    page_bytes: Some(32),
};
