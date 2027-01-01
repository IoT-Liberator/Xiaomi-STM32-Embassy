//! 3H filter persistence with a synthetic EEPROM and independently fixed addresses.
use drv_ee24::Ee24;
use embassy_futures::block_on;
use embedded_hal_async::{
    delay::DelayNs,
    i2c::{ErrorKind, ErrorType, I2c, Operation},
};
use purifier_storage::{
    Storage,
    layout::{
        Layout,
        full_records::{Cell, FilterId},
    },
};

const USED: usize = 0x0244;
const FILTER_ID_ADDRESS: usize = 0x0400;
const OLD_FILTER_ID: [u8; 7] = [1, 2, 3, 4, 5, 6, 7];
const NEW_FILTER_ID: [u8; 7] = [8, 9, 10, 11, 12, 13, 14];
const OLD_USE: u32 = 360_000;
const NEW_USE: u32 = 180;

struct Eeprom {
    bytes: [u8; 8192],
    fail_use: bool,
    writes: Vec<(usize, usize)>,
    before_cut: usize,
    cut_bytes: usize,
}
impl Eeprom {
    fn new() -> Self {
        let mut bytes = [0xff; 8192];
        bytes[0x20..0x30].copy_from_slice(b"smartmi_air_ma4\0");
        bytes[USED..USED + 4].copy_from_slice(&OLD_USE.to_le_bytes());
        bytes[FILTER_ID_ADDRESS..FILTER_ID_ADDRESS + 7].copy_from_slice(&OLD_FILTER_ID);
        bytes[FILTER_ID_ADDRESS + 7] = 0x5a;
        Self {
            bytes,
            fail_use: false,
            writes: Vec::new(),
            before_cut: usize::MAX,
            cut_bytes: 0,
        }
    }
}

impl ErrorType for Eeprom {
    type Error = ErrorKind;
}
impl I2c for Eeprom {
    async fn transaction(
        &mut self,
        address: u8,
        ops: &mut [Operation<'_>],
    ) -> Result<(), ErrorKind> {
        assert_eq!(address, 0x50);
        match *ops {
            [Operation::Write(&[hi, lo]), Operation::Read(ref mut out)] => {
                let at = usize::from(u16::from_be_bytes([hi, lo]));
                out.copy_from_slice(&self.bytes[at..at + out.len()]);
            }
            [Operation::Write(&[hi, lo, ref data @ ..])] => {
                let at = usize::from(u16::from_be_bytes([hi, lo]));
                if self.fail_use && at == USED {
                    return Err(ErrorKind::Other);
                }
                if self.writes.len() == self.before_cut {
                    let written = core::mem::take(&mut self.cut_bytes);
                    for (offset, &byte) in data.iter().enumerate() {
                        if written & (1 << offset) != 0 {
                            self.bytes[at + offset] = byte;
                        }
                    }
                    return Err(ErrorKind::Other);
                }
                self.writes.push((at, data.len()));
                self.bytes[at..at + data.len()].copy_from_slice(data);
            }
            _ => panic!("unexpected EEPROM transaction"),
        }
        Ok(())
    }
}

struct Delay;
impl DelayNs for Delay {
    async fn delay_ns(&mut self, _: u32) {}
}

fn storage() -> Storage<Layout, { Cell::COUNT }> {
    Storage::new(
        Ee24::new(0x50, GEOMETRY, 8192).unwrap(),
        Layout::for_model(purifier_profiles::Model::Mb3).unwrap(),
    )
}

fn stored_use(eeprom: &Eeprom) -> u32 {
    u32::from_le_bytes(eeprom.bytes[USED..USED + 4].try_into().unwrap())
}

#[test]
fn the_replacement_filter_id_is_never_valid_while_its_use_write_fails() {
    block_on(async {
        let mut eeprom = Eeprom::new();
        let storage = storage();
        assert_eq!(storage.load(&mut eeprom, &mut [0; 8192]).await, Ok(true));
        eeprom.fail_use = true;
        assert!(
            !storage
                .persist_filter_use(&mut eeprom, &mut Delay, Some(NEW_FILTER_ID), NEW_USE)
                .await
        );

        assert!(
            eeprom.bytes[FILTER_ID_ADDRESS + 7] != 0x5a
                || eeprom.bytes[FILTER_ID_ADDRESS..FILTER_ID_ADDRESS + 7] == OLD_FILTER_ID,
            "new filter ID became valid while FILTER_USE still belongs to the old filter ID"
        );
        assert_eq!(stored_use(&eeprom), OLD_USE);
        assert_eq!(storage.filter_id(), Some(FilterId::Interrupted));
        // Repairing the bus allows ordinary settings writes, but must never
        // replay a wear update outside its ordered identity transaction.
        eeprom.fail_use = false;
        storage.want(Cell::USE_TIME.index(), 12);
        storage.flush(&mut eeprom, &mut Delay, |_, _| {}).await;
        assert_eq!(&eeprom.bytes[0x0048..0x004c], &12u32.to_le_bytes());
        assert_eq!(stored_use(&eeprom), OLD_USE);
        assert_eq!(
            storage
                .flush_next(&mut (0..Cell::COUNT), &mut eeprom, &mut Delay)
                .await,
            None
        );
        assert_eq!(stored_use(&eeprom), OLD_USE);
        assert!(
            storage
                .persist_filter_use(&mut eeprom, &mut Delay, Some(NEW_FILTER_ID), NEW_USE)
                .await
        );
        assert_eq!(storage.filter_id(), Some(FilterId::Known(NEW_FILTER_ID)));
        assert_eq!(stored_use(&eeprom), NEW_USE);
    });
}

#[test]
fn each_interrupted_page_write_reopens_as_a_complete_pair_or_needs_a_tag() {
    block_on(async {
        let pages = [
            (FILTER_ID_ADDRESS, 8),
            (FILTER_ID_ADDRESS, 8),
            (USED, 4),
            (FILTER_ID_ADDRESS, 8),
        ];
        for (page, &(_, width)) in pages.iter().enumerate() {
            for cut in 0..(1 << width) {
                let mut eeprom = Eeprom::new();
                eeprom.before_cut = page;
                eeprom.cut_bytes = cut;
                let running = storage();
                assert_eq!(running.load(&mut eeprom, &mut [0; 8192]).await, Ok(true));
                assert!(
                    !running
                        .persist_filter_use(&mut eeprom, &mut Delay, Some(NEW_FILTER_ID), NEW_USE)
                        .await
                );
                assert_eq!(eeprom.writes, pages[..page], "page {page}, mask {cut:#x}");

                let restarted = storage();
                assert_eq!(restarted.load(&mut eeprom, &mut [0; 8192]).await, Ok(true));
                match restarted.filter_id().unwrap() {
                    FilterId::Known(OLD_FILTER_ID) => assert_eq!(stored_use(&eeprom), OLD_USE),
                    FilterId::Known(NEW_FILTER_ID) => assert_eq!(stored_use(&eeprom), NEW_USE),
                    FilterId::Interrupted => {
                        assert!(
                            !restarted
                                .persist_filter_use(&mut eeprom, &mut Delay, None, 45)
                                .await
                        );
                    }
                    _ => {
                        panic!("unexpected filter ID after page {page}, mask {cut:#x}")
                    }
                }

                eeprom.before_cut = usize::MAX;
                assert!(
                    restarted
                        .persist_filter_use(&mut eeprom, &mut Delay, Some(NEW_FILTER_ID), NEW_USE)
                        .await
                );
                assert_eq!(restarted.filter_id(), Some(FilterId::Known(NEW_FILTER_ID)));
                assert_eq!(stored_use(&eeprom), NEW_USE);
            }
        }
    });
}

#[test]
fn an_original_memory_without_a_filter_id_keeps_its_layout() {
    block_on(async {
        let mut eeprom = Eeprom::new();
        eeprom.bytes[FILTER_ID_ADDRESS..FILTER_ID_ADDRESS + 8].fill(0xff);
        let storage = storage();
        assert_eq!(storage.load(&mut eeprom, &mut [0; 8192]).await, Ok(true));
        assert_eq!(storage.filter_id(), Some(FilterId::Unset));
        assert!(
            storage
                .persist_filter_use(&mut eeprom, &mut Delay, None, OLD_USE + 1)
                .await
        );
        assert_eq!(eeprom.writes, [(USED, 4)]);

        assert!(
            storage
                .persist_filter_use(&mut eeprom, &mut Delay, Some(OLD_FILTER_ID), OLD_USE + 1)
                .await
        );
        assert_eq!(storage.filter_id(), Some(FilterId::Known(OLD_FILTER_ID)));
        assert_eq!(
            &eeprom.bytes[FILTER_ID_ADDRESS..FILTER_ID_ADDRESS + 7],
            &OLD_FILTER_ID
        );
        assert_eq!(eeprom.bytes[FILTER_ID_ADDRESS + 7], 0x5a);
        eeprom.writes.clear();
        assert!(
            storage
                .persist_filter_use(&mut eeprom, &mut Delay, Some(OLD_FILTER_ID), OLD_USE + 2)
                .await
        );
        assert_eq!(eeprom.writes, [(USED, 4)]);
    });
}

#[test]
fn only_the_layout_selects_the_ordered_filter_record() {
    const MB3: purifier_profiles::BufferedModel = purifier_profiles::Model::Mb3.expect_buffered();
    const MEB1: purifier_profiles::BufferedModel = purifier_profiles::Model::Meb1.expect_buffered();
    block_on(async {
        let mut bus = Eeprom::new();
        // An extra unused slot must not disable the ordered transaction.
        let padded: Storage<Layout, 35> = Storage::new(
            Ee24::new(0x50, GEOMETRY, 8192).unwrap(),
            Layout::for_model(MB3.model()).unwrap(),
        );
        assert_eq!(padded.load(&mut bus, &mut [0; 8192]).await, Ok(true));
        assert_eq!(padded.filter_id(), Some(FilterId::Known(OLD_FILTER_ID)));
        assert!(
            padded
                .persist_filter_use(&mut bus, &mut Delay, Some(NEW_FILTER_ID), NEW_USE)
                .await
        );
        assert_eq!(padded.filter_id(), Some(FilterId::Known(NEW_FILTER_ID)));
        assert_eq!(stored_use(&bus), NEW_USE);

        // A 34-slot buffer on Elite does not give it a filter mirror.
        // Its slot zero is power and must remain independently writable.
        bus.writes.clear();
        bus.bytes.fill(0xff);
        let elite: Storage<Layout, 34> = Storage::new(
            Ee24::new(0x50, GEOMETRY, 368).unwrap(),
            Layout::for_model(MEB1.model()).unwrap(),
        );
        assert_eq!(elite.load(&mut bus, &mut [0; 368]).await, Ok(true));
        assert_eq!(elite.filter_id(), None);
        assert!(
            !elite
                .persist_filter_use(&mut bus, &mut Delay, None, OLD_USE)
                .await
        );
        assert!(elite.want(0, 1));
        elite.flush(&mut bus, &mut Delay, |_, _| {}).await;
        assert_eq!(bus.writes, [(0, 1)]);
        assert_eq!(bus.bytes[0], 1);
    });
}

const GEOMETRY: drv_ee24::SerialMemory = drv_ee24::SerialMemory {
    address_bytes: 2,
    capacity: None,
    page_bytes: Some(32),
};
