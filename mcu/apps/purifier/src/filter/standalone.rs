//! An EEPROM wear record without a reader cannot identify a filter.
use super::NumericUsage;
use crate::Appliance;
use purifier_core::{
    FilterLife,
    filter::{FilterAccount, Lifetime, WearClock},
    profile::AirSample,
};
use purifier_profiles::{
    catalogue::{Product, Storage},
    devices::RFID,
    storage::FilterRecord,
};

pub(crate) struct Standalone {
    record: FilterRecord,
    clock: WearClock,
    usage: NumericUsage,
    lifetime: Lifetime,
}

// An embedded build has one storage codec. Host tests can substitute the
// layout at runtime. Keep that distinction at the storage boundary.
const SPARSE_COUNTERS: bool = cfg!(any(sparse_storage, not(target_arch = "arm")));

impl crate::BufferedIo {
    pub(super) fn unbound_filter(&self) -> Option<&Standalone> {
        if SPARSE_COUNTERS {
            self.standalone_filter.as_ref()
        } else {
            None
        }
    }

    pub(super) fn unbound_filter_mut(&mut self) -> Option<&mut Standalone> {
        if SPARSE_COUNTERS {
            self.standalone_filter.as_mut()
        } else {
            None
        }
    }
}

impl Standalone {
    pub(crate) fn for_product(product: &Product) -> Option<Self> {
        let Storage::Sparse(layout) = product.storage else {
            return None;
        };
        // A sparse counter has no UID. On a board with a reader, the tag
        // remains authoritative and the unrelated record is left untouched.
        if product.board.i2c_route(RFID).is_some() {
            return None;
        }
        Some(Self {
            record: layout.filter,
            clock: WearClock::new(),
            usage: NumericUsage::initial(layout.filter),
            lifetime: product.filter_lifetime,
        })
    }

    pub(super) fn step(&mut self, now: u64, running: bool, air: AirSample) {
        if let Some(wear) = self.clock.charge(now, running, || air.band()) {
            self.usage.second(wear);
        }
    }

    fn account(&self) -> FilterAccount {
        FilterAccount::new(self.usage.report_seconds(), self.lifetime)
    }

    fn life(&self) -> FilterLife {
        self.account().life()
    }

    pub(super) fn days_left(&self) -> u16 {
        self.account().days_left()
    }
}

impl Appliance {
    /// Restore an EEPROM counter only when the product has no tag reader.
    pub fn restore_filter(&mut self, seconds: u32) {
        if let Some(filter) = self.io.unbound_filter_mut() {
            filter.usage.restore(filter.record, seconds);
        }
    }

    /// Checkpoint the unbound filter record when due.
    pub fn filter_checkpoint(&mut self, saved: u32) -> Option<u32> {
        let power = self.settings().power;
        self.io.unbound_filter_mut()?.usage.checkpoint(saved, power)
    }

    pub(crate) fn filter_life(&self) -> Option<FilterLife> {
        self.io
            .unbound_filter()
            .map(Standalone::life)
            .or_else(|| self.io.filter.life())
    }

    pub(super) fn standalone_filter_reset(&mut self) -> bool {
        if let Some(filter) = self.io.unbound_filter_mut() {
            filter.usage.reset();
            true
        } else {
            false
        }
    }

    #[cfg(any(feature = "board", test))]
    pub(crate) fn standalone_filter_use(&self) -> Option<u32> {
        Some(self.io.unbound_filter()?.usage.report_seconds())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::task::Poll;
    use purifier_core::{Mode, xmodem::crc};
    use purifier_profiles::{Model, storage::SparseLayout};
    use purifier_storage::sparse::{Port, Preference, Records};

    struct Memory {
        app: Appliance,
        bytes: [u8; 0x120],
        writes: usize,
        corrupt_readback: bool,
    }

    impl Port for Memory {
        fn read(&mut self, address: u16, bytes: &mut [u8]) -> Poll<bool> {
            let at = usize::from(address);
            bytes.copy_from_slice(&self.bytes[at..at + bytes.len()]);
            if self.corrupt_readback && self.writes != 0 {
                bytes[0] ^= 1;
            }
            Poll::Ready(true)
        }

        fn program(&mut self, address: u16, bytes: &[u8]) -> Poll<bool> {
            let at = usize::from(address);
            self.bytes[at..at + bytes.len()].copy_from_slice(bytes);
            self.writes += 1;
            Poll::Ready(true)
        }

        fn restore_filter(&mut self, seconds: u32) {
            self.app.restore_filter(seconds);
        }

        fn filter_checkpoint(&mut self, saved: u32) -> Option<u32> {
            self.app.filter_checkpoint(saved)
        }

        fn can_restore(&self, preference: Preference) -> bool {
            self.app.can_restore_preference(preference)
        }

        fn restore(&mut self, preference: Preference, value: u16) -> bool {
            self.app.apply_preference(preference, value)
        }

        fn requested(&self, preference: Preference) -> Option<u16> {
            self.app.preference(preference)
        }
    }

    impl Memory {
        fn with_product(product: &Product) -> (Self, SparseLayout) {
            let Storage::Sparse(layout) = product.storage else {
                panic!("test requires a sparse schema");
            };
            let mut app = Appliance::stopped(Model::Mb3.expect_buffered(), Default::default(), 0);
            app.io.standalone_filter = Standalone::for_product(product);
            app.io.link.model_state.unit_unset = true;
            (
                Self {
                    app,
                    bytes: [0xa5; 0x120],
                    writes: 0,
                    corrupt_readback: false,
                },
                layout,
            )
        }

        fn seed_crc(&mut self, at: usize, payload: &[u8]) {
            let end = at + payload.len();
            self.bytes[at..end].copy_from_slice(payload);
            self.bytes[end..end + 2].copy_from_slice(&crc(payload).to_le_bytes());
        }
    }

    #[test]
    fn buffered_preferences_and_standalone_reset_preserve_unmapped_bytes() {
        for model in [Model::Mb4, Model::Rmb1] {
            let (mut memory, layout) = Memory::with_product(model.product());
            let used = 3_720_u32;
            let (filter, end) = match layout.filter {
                FilterRecord::MinutesWithCrc => {
                    memory.seed_crc(0x20, &[0]);
                    memory.seed_crc(0x60, &[1]);
                    memory.seed_crc(0xa0, &[2]);
                    memory.seed_crc(0x100, &900_u16.to_le_bytes());
                    memory.seed_crc(0xe0, &(used / 60).to_le_bytes());
                    (0xe0, 0xe6)
                }
                FilterRecord::Seconds => {
                    memory.bytes[0x0b..0x0d].copy_from_slice(&[2, 0]);
                    memory.bytes[0x0d..0x11].copy_from_slice(&used.to_le_bytes());
                    memory.bytes[0x11..0x13].copy_from_slice(&[1, 2]);
                    memory.bytes[0x15] = 1;
                    memory.bytes[0x18] = 2;
                    (0x0d, 0x11)
                }
            };
            assert!(memory.app.apply_preference(Preference::Mode, 1));
            let original = memory.bytes;
            let mut records = Records::new(layout);
            for _ in 0..40 {
                records.step(&mut memory);
                if records.startup_resolved() {
                    break;
                }
            }
            assert!(records.startup_resolved());
            assert_eq!(memory.app.settings().mode, Mode::Sleep);
            assert!(!memory.app.settings().buzzer);
            assert_eq!(memory.app.filter_life().unwrap().used_hours, 1);
            if layout.filter == FilterRecord::Seconds {
                assert_eq!(memory.app.preference(Preference::TemperatureUnit), Some(2));
                assert_eq!(memory.app.preference(Preference::FavoriteLevel), Some(2));
                assert!(memory.app.settings().child_lock);
            } else {
                assert_eq!(memory.app.preference(Preference::FavoriteRpm), Some(900));
            }
            assert_eq!(memory.app.standalone_filter_use(), Some(used));
            let air = AirSample {
                pm25: Some(70),
                coarse: None,
            };
            let speed = purifier_core::profile::Rpm::new(900);
            memory.app.account_filter(0, 0, speed, air, None);
            memory.app.account_filter(1000, 0, speed, air, None);
            assert!(memory.app.standalone_filter_use().unwrap() > used);
            assert!(!memory.app.tag_known());
            assert!(memory.app.take_filter_record().is_none());

            memory.app.reset_filter();
            memory.app.restore_filter(used);
            assert_eq!(memory.app.standalone_filter_use(), Some(0));
            records.step(&mut memory); // queue reset
            records.step(&mut memory); // program
            assert_eq!(memory.writes, 1);
            assert_eq!(&memory.bytes[filter..end], &[0; 6][..end - filter]);
            assert_eq!(&memory.bytes[..filter], &original[..filter]);
            assert_eq!(&memory.bytes[end..], &original[end..]);

            memory.corrupt_readback = true;
            records.step(&mut memory);
            assert!(records.faulted());
            for _ in 0..40 {
                records.step(&mut memory);
            }
            assert_eq!(memory.writes, 1, "an uncertain write cannot replay");
        }
    }

    #[test]
    fn sparse_layout_on_borrowed_f4_board_keeps_rfid_authoritative() {
        let f4 = Model::Mb3.product();
        for model in [Model::Mb4, Model::Rmb1] {
            let product = Product {
                storage: model.product().storage,
                identity: f4.identity,
                board: f4.board,
                loader: f4.loader,
                execution: f4.execution,
                inputs: f4.inputs,
                ui: f4.ui,
                motor: f4.motor,
                protocol: f4.protocol,
                drive: f4.drive,
                treatment: f4.treatment,
                outputs: f4.outputs,
                filter_lifetime: f4.filter_lifetime,
                sht4x_conversion: f4.sht4x_conversion,
            };
            let (mut memory, _) = Memory::with_product(&product);
            let app = &mut memory.app;
            app.restore_filter(7200);
            assert!(app.filter_life().is_none());
            assert_eq!(app.filter_checkpoint(7200), None);
            assert!(!app.tag_read([1; 7], 0));
            assert_eq!(app.filter_life().unwrap().used_hours, 0);
            assert!(!app.tag_read([2; 7], 3600));
            assert_eq!(app.filter_life().unwrap().used_hours, 1);
            assert_eq!(app.filter_checkpoint(7200), None);
        }
    }
}
