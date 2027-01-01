//! Synthetic sparse images. CRC fixtures were calculated independently
//! with CRC-16/XMODEM, initial register zero.
extern crate std;
use super::*;
use Preference::{
    Brightness, Buzzer, ChildLock, FavoriteLevel, FavoriteRpm, Mode, TemperatureUnit,
};
use PreferenceMap::{ByteCells, CrcRecords};

const CHECKSUMMED: SparseLayout = SparseLayout {
    preferences: CrcRecords,
    filter: FilterRecord::MinutesWithCrc,
};
const PLAIN: SparseLayout = SparseLayout {
    preferences: ByteCells,
    filter: FilterRecord::Seconds,
};
use std::collections::BTreeMap;
use std::vec;
use std::vec::Vec;

type Machine = Eeprom<false>;

struct Eeprom<const SPLIT: bool> {
    image: [u8; 320],
    usage: Option<u32>,
    live: BTreeMap<Preference, u16>,
    reads: usize,
    writes: Vec<(u16, Vec<u8>)>,
    pending: bool,
    fail_read: bool,
    fail_program: bool,
}

impl<const SPLIT: bool> Eeprom<SPLIT> {
    fn new(layout: SparseLayout) -> Self {
        let mut image = [0x93; 320];
        match layout.preferences {
            CrcRecords => {
                image[32..35].copy_from_slice(&[0, 0, 0]);
                image[96..99].copy_from_slice(&[6, 198, 96]);
                image[160..163].copy_from_slice(&[1, 33, 16]);
                image[256..260].copy_from_slice(&[105, 6, 116, 209]); // 1641 RPM
            }
            ByteCells => {
                for (offset, value) in [(11, 1), (12, 0), (17, 1), (18, 7), (21, 1), (24, 2)] {
                    image[offset] = value;
                }
            }
        }
        Self {
            image,
            usage: None,
            live: BTreeMap::new(),
            reads: 0,
            writes: Vec::new(),
            pending: false,
            fail_read: false,
            fail_program: false,
        }
    }

    fn run(&mut self, records: &mut Records) {
        for _ in 0..50 {
            records.step(self);
        }
    }
}

impl<const SPLIT: bool> Port for Eeprom<SPLIT> {
    const FILTER_SPLIT: Option<usize> = if SPLIT { Some(3) } else { None };
    fn read(&mut self, address: u16, bytes: &mut [u8]) -> Poll<bool> {
        if self.pending {
            return Poll::Pending;
        }
        self.reads += 1;
        bytes.copy_from_slice(&self.image[usize::from(address)..][..bytes.len()]);
        Poll::Ready(!self.fail_read)
    }
    fn program(&mut self, address: u16, bytes: &[u8]) -> Poll<bool> {
        if self.pending {
            return Poll::Pending;
        }
        self.writes.push((address, bytes.to_vec()));
        self.image[usize::from(address)..][..bytes.len()].copy_from_slice(bytes);
        Poll::Ready(!self.fail_program)
    }
    fn restore_filter(&mut self, seconds: u32) {
        self.usage.get_or_insert(seconds);
    }
    fn filter_checkpoint(&mut self, _: u32) -> Option<u32> {
        self.usage
    }
    fn can_restore(&self, preference: Preference) -> bool {
        !self.live.contains_key(&preference)
    }
    fn restore(&mut self, property: Preference, value: u16) -> bool {
        self.live.insert(property, value);
        true
    }
    fn requested(&self, property: Preference) -> Option<u16> {
        self.live.get(&property).copied()
    }
}

#[test]
fn startup_resolves_after_preferences_are_applied_or_storage_fails() {
    for layout in [CHECKSUMMED, PLAIN] {
        let mut records = Records::new(layout);
        let mut machine = Machine::new(layout);
        machine.pending = true;
        records.step(&mut machine);
        assert!(!records.startup_resolved());

        machine.pending = false;
        for _ in 0..(2 + 2 * records.fields.len()) {
            records.step(&mut machine);
            assert!(!records.startup_resolved());
        }
        assert!(machine.live.is_empty());
        records.step(&mut machine);
        assert!(records.startup_resolved());
        assert_eq!(machine.live[&Mode], 1);

        let mut records = Records::new(layout);
        machine.fail_read = true;
        records.step(&mut machine);
        assert!(records.startup_resolved());
        assert!(records.faulted());
    }
}

#[test]
fn only_complete_valid_requests_are_restored_and_only_changes_are_written() {
    for layout in [CHECKSUMMED, PLAIN] {
        let mut machine = Machine::new(layout);
        let mut records = Records::new(layout);
        let mut expected = machine.image;
        machine.run(&mut records);
        let mut live = BTreeMap::from([(Buzzer, 0), (Mode, 1)]);
        let (property, value, address, bytes): (_, _, _, &[u8]) = match layout.preferences {
            CrcRecords => {
                live.extend([(Brightness, 6), (FavoriteRpm, 1641)]);
                (FavoriteRpm, 1557, 256, &[21, 6, 64, 156])
            }
            ByteCells => {
                live.extend([
                    (Brightness, 1),
                    (FavoriteLevel, 7),
                    (ChildLock, 1),
                    (TemperatureUnit, 2),
                ]);
                (FavoriteLevel, 0, 18, &[0])
            }
        };
        assert_eq!(machine.live, live);
        assert!(machine.writes.is_empty());
        assert_eq!(machine.reads, 2 + 2 * live.len());
        machine.live.extend([(property, value), (ChildLock, 1)]);
        machine.run(&mut records);
        expected[usize::from(address)..][..bytes.len()].copy_from_slice(bytes);
        assert_eq!(machine.image, expected);
        assert_eq!(machine.writes, [(address, bytes.to_vec())]);
        assert_eq!(machine.reads, 2 + 2 * live.len() + 1);
    }
}

#[test]
fn invalid_checksums_erased_fields_and_out_of_range_values_are_never_repaired() {
    for (layout, offset, bad) in [
        (CHECKSUMMED, 98, &[97][..]),           // invalid CRC
        (CHECKSUMMED, 96, &[9, 41, 145]),       // valid CRC, invalid brightness
        (CHECKSUMMED, 256, &[43, 1, 61, 202]),  // 299 RPM
        (CHECKSUMMED, 256, &[153, 8, 123, 35]), // 2201 RPM
        (PLAIN, 11, &[3]),
        (PLAIN, 12, &[2]),
        (PLAIN, 17, &[3]),
        (PLAIN, 18, &[15]),
        (PLAIN, 21, &[2]),
        (PLAIN, 24, &[0]),
        (PLAIN, 24, &[255]),
    ] {
        let mut machine = Machine::new(layout);
        machine.image[offset..][..bad.len()].copy_from_slice(bad);
        machine.run(&mut Records::new(layout));
        assert!(machine.live.is_empty());
        assert!(machine.writes.is_empty());
    }
}

#[test]
fn two_good_but_different_passes_never_enable_restore_or_sync() {
    let mut machine = Machine::new(PLAIN);
    let mut records = Records::new(PLAIN);
    for _ in 0..8 {
        records.step(&mut machine);
    }
    machine.image[24] = 1;
    machine.run(&mut records);
    assert_eq!(machine.reads, 14);
    assert!(machine.live.is_empty());
    assert!(machine.writes.is_empty());
}

#[test]
fn an_unverified_program_never_causes_another_write() {
    for failure in ["write", "read", "mismatch"] {
        let mut machine = Machine::new(PLAIN);
        let mut records = Records::new(PLAIN);
        machine.run(&mut records);
        machine.live.insert(FavoriteLevel, 8);
        machine.fail_program = failure == "write";
        machine.fail_read = failure == "read";
        for _ in 0..6 {
            records.step(&mut machine);
            if !machine.writes.is_empty() {
                break;
            }
        }
        if failure == "mismatch" {
            machine.image[18] = 6;
        }
        machine.run(&mut records);
        machine.live.insert(Buzzer, 1);
        machine.run(&mut records);
        assert_eq!(machine.writes.len(), 1);
        assert_eq!(machine.reads, if failure == "write" { 14 } else { 15 });
        assert!(!records.tracking());
    }
}

#[test]
fn pending_transfer_keeps_its_value_and_a_later_request_is_not_lost() {
    let mut machine = Machine::new(PLAIN);
    let mut records = Records::new(PLAIN);
    machine.run(&mut records);
    machine.live.insert(FavoriteLevel, 12);
    machine.pending = true;
    machine.run(&mut records);
    assert!(machine.writes.is_empty());
    machine.live.insert(FavoriteLevel, 7);
    machine.pending = false;
    machine.run(&mut records);
    assert_eq!(machine.writes, [(18, [12].to_vec()), (18, [7].to_vec())]);
    assert_eq!(machine.reads, 16);
}

#[test]
fn direct_favorite_includes_both_endpoints_and_rejects_the_neighbours() {
    let mut machine = Machine::new(CHECKSUMMED);
    let mut records = Records::new(CHECKSUMMED);
    machine.run(&mut records);
    for rpm in [299, 300, 2201, 2200] {
        machine.live.insert(FavoriteRpm, rpm);
        machine.run(&mut records);
    }
    assert_eq!(
        machine.writes,
        [
            (256, [44, 1, 170, 83].to_vec()),
            (256, [152, 8, 74, 16].to_vec())
        ]
    );
}

#[test]
fn report_baseline_is_set_only_on_the_last_restore() {
    for layout in [CHECKSUMMED, PLAIN] {
        let mut machine = Machine::new(layout);
        let mut records = Records::new(layout);
        let fields = if layout == CHECKSUMMED { 4 } else { 6 };
        for step in 1..=2 * fields + 3 {
            assert_eq!(records.step(&mut machine), step == 2 * fields + 3);
        }
        assert_eq!(machine.live.len(), fields);
        machine.live.insert(Buzzer, 1);
        for _ in 0..20 {
            assert!(!records.step(&mut machine));
        }
        assert_eq!(machine.writes.len(), 1);
    }
}

#[test]
fn command_on_the_last_startup_read_owns_only_the_requested_setting() {
    for layout in [CHECKSUMMED, PLAIN] {
        let mut machine = Machine::new(layout);
        let mut records = Records::new(layout);
        let count = if layout == CHECKSUMMED { 10 } else { 14 };
        for _ in 0..count {
            assert!(!records.step(&mut machine));
        }
        machine.live.insert(Mode, 0);
        machine.run(&mut records);
        assert_eq!(machine.live[&Mode], 0);
        assert_eq!(machine.live.get(&Buzzer), Some(&0));
        match layout.preferences {
            CrcRecords => {
                assert_eq!(machine.live[&Brightness], 6);
                assert_eq!(machine.live[&FavoriteRpm], 1641);
                assert_eq!(machine.writes, [(160, [0, 0, 0].to_vec())]);
            }
            ByteCells => {
                assert_eq!(machine.live[&FavoriteLevel], 7);
                assert_eq!(machine.live[&ChildLock], 1);
                assert_eq!(machine.live[&TemperatureUnit], 2);
                assert_eq!(machine.writes, [(11, [0].to_vec())]);
            }
        }
        assert!(!records.faulted());
        assert_eq!(machine.reads, count + 1);
    }
}

#[test]
fn filter_counter_converts_units_and_checks_readback_before_another_write() {
    for preferences in [ByteCells, CrcRecords] {
        for (filter, address, width) in [
            (FilterRecord::MinutesWithCrc, 224, 6),
            (FilterRecord::Seconds, 13, 4),
        ] {
            let layout = SparseLayout {
                preferences,
                filter,
            };
            let mut machine = Machine::new(layout);
            machine.image[address..address + width].fill(0);
            let mut records = Records::new(layout);
            machine.run(&mut records);
            assert_eq!(machine.usage, Some(0));
            machine.usage = Some(3600);
            for _ in 0..10 {
                records.step(&mut machine);
                if !machine.writes.is_empty() {
                    break;
                }
            }
            let bytes = &machine.writes[0].1;
            assert_eq!(bytes.len(), width);
            let raw: u32 = if filter == FilterRecord::Seconds {
                3600
            } else {
                60
            };
            assert_eq!(&bytes[..4], &raw.to_le_bytes());
            if filter == FilterRecord::MinutesWithCrc {
                assert_eq!(crc(&bytes[..4]).to_le_bytes(), bytes[4..]);
            }
            machine.image[address] ^= 1;
            machine.usage = Some(7200);
            machine.run(&mut records);
            assert_eq!(machine.writes.len(), 1);
            assert!(!records.tracking());
        }
    }
}

#[test]
fn unrecognized_crc_does_not_replace_preferences_or_authorize_repairs() {
    let mut machine = Machine::new(CHECKSUMMED);
    let mut records = Records::new(CHECKSUMMED);
    machine.run(&mut records);
    assert_eq!(machine.live.len(), 4);
    assert_eq!(machine.usage, None);
    machine.usage = Some(3600);
    machine.run(&mut records);
    assert!(machine.writes.is_empty());
}

#[test]
fn blank_seconds_record_is_replaced_only_on_reset_even_during_boot() {
    for early in [true, false] {
        let mut machine = Machine::new(PLAIN);
        machine.image[13..17].fill(255);
        let mut records = Records::new(PLAIN);
        records.step(&mut machine);
        if !early {
            machine.run(&mut records);
            assert_eq!(machine.usage, Some(u32::MAX));
            assert!(machine.writes.is_empty());
        }
        machine.usage = Some(0);
        machine.run(&mut records);
        assert_eq!(machine.writes, [(13, [0; 4].to_vec())]);
        assert_eq!(machine.usage, Some(0));
    }
}

fn carry_checkpoint<const SPLIT: bool>() -> (Eeprom<SPLIT>, Records) {
    let mut machine = Eeprom::<SPLIT>::new(PLAIN);
    machine.image[13..17].copy_from_slice(&0x00ff_ffff_u32.to_le_bytes());
    let mut records = Records::new(PLAIN);
    machine.run(&mut records);
    assert_eq!(machine.usage, Some(0x00ff_ffff));
    machine.usage = Some(0x0100_0e0f); // one hour later
    (machine, records)
}

#[test]
fn carry_within_one_physical_page_keeps_one_program_and_one_readback() {
    let (mut machine, mut records) = carry_checkpoint::<false>();
    machine.run(&mut records);
    assert_eq!(machine.writes, [(13, vec![15, 14, 0, 1])]);
    assert_eq!(machine.reads, 14 + 1);
    assert!(records.tracking());
}

#[test]
fn split_checkpoint_does_not_restore_wrapped_low_seconds_on_reboot() {
    let (mut machine, mut records) = carry_checkpoint::<true>();
    let mut expected = machine.image;
    let mut writes = 0;
    for _ in 0..50 {
        records.step(&mut machine);
        if machine.writes.len() > writes {
            writes += 1;
            match writes {
                1 => expected[16] = 0xfe,
                2 => expected[13..16].copy_from_slice(&[15, 14, 0]),
                3 => expected[16] = 1,
                _ => panic!("unexpected write"),
            }
            assert_eq!(machine.image, expected);
            let mut reboot = Eeprom::<true>::new(PLAIN);
            reboot.image = machine.image;
            let mut recovered = Records::new(PLAIN);
            reboot.run(&mut recovered);
            assert_eq!(reboot.live[&Mode], 1);
            assert_eq!(reboot.usage, (writes == 3).then_some(0x0100_0e0f));
            assert_eq!(recovered.faulted(), writes != 3);
            assert!(reboot.writes.is_empty());
            if writes != 3 {
                reboot.usage = Some(0); // explicit reset after a stable double read
                reboot.run(&mut recovered);
                assert_eq!(reboot.writes, [(13, vec![0; 3]), (16, vec![0])]);
                assert!(!recovered.faulted());
            }
        }
    }
    assert_eq!(writes, 3);
    assert_eq!(machine.reads, 14 + 3);
    assert!(records.tracking());
    assert!(!records.faulted());
}

#[test]
fn split_carry_stops_at_each_unverified_page() {
    for (after_write, corrupt) in [(1, 16), (2, 13), (2, 16), (3, 16)] {
        let (mut machine, mut records) = carry_checkpoint::<true>();
        for _ in 0..50 {
            records.step(&mut machine);
            if machine.writes.len() == after_write {
                break;
            }
        }
        machine.image[corrupt] ^= 1;
        machine.run(&mut records);
        assert!(records.faulted());
        assert_eq!(machine.writes.len(), after_write);
    }
}

#[test]
fn split_counter_leaves_erased_high_bytes_alone() {
    for value in [0xff00_0000, 0xff00_0e0f, u32::MAX] {
        let mut machine = Eeprom::<true>::new(PLAIN);
        machine.image[13..17].copy_from_slice(&value.to_le_bytes());
        let mut records = Records::new(PLAIN);
        machine.run(&mut records);
        assert!(!records.faulted());
        assert_eq!(machine.usage, Some(value));
        assert!(machine.writes.is_empty());
    }
}

#[test]
fn the_same_filter_layout_uses_the_installed_page_limit() {
    let memory = drv_ee24::SerialMemory {
        address_bytes: 2,
        capacity: None,
        page_bytes: None,
    };
    for (page_bytes, expected) in [
        (None, Some(3)),
        (Some(8), Some(3)),
        (Some(16), Some(3)),
        (Some(32), None),
    ] {
        let part = drv_ee24::SerialMemory {
            page_bytes,
            ..memory
        };
        assert_eq!(filter_split(PLAIN, part), expected);
        assert_eq!(filter_split(CHECKSUMMED, part), None);
    }
}

#[test]
#[should_panic(expected = "exceed EEPROM capacity")]
fn logical_range_must_fit_an_identified_device() {
    filter_split(
        CHECKSUMMED,
        drv_ee24::SerialMemory {
            address_bytes: 2,
            capacity: Some(256),
            page_bytes: Some(16),
        },
    );
}
