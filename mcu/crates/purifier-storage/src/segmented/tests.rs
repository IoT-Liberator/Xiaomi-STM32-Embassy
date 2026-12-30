//! Synthetic sparse images. CRC fixtures were calculated independently
//! with CRC-16/XMODEM, initial register zero.
extern crate std;
use super::*;
use PropertyLayout::{DirectRpm, Indexed};
use std::collections::BTreeMap;
use std::vec::Vec;

struct Machine {
    image: [u8; 320],
    usage: Option<u32>,
    live: BTreeMap<(u16, u16), u16>,
    reads: usize,
    writes: Vec<(u16, Vec<u8>)>,
    pending: bool,
    fail_read: bool,
    fail_program: bool,
}

impl Machine {
    fn new(layout: PropertyLayout) -> Self {
        let mut image = [0x93; 320];
        match layout {
            DirectRpm => {
                image[32..35].copy_from_slice(&[0, 0, 0]);
                image[96..99].copy_from_slice(&[6, 198, 96]);
                image[160..163].copy_from_slice(&[1, 33, 16]);
                image[256..260].copy_from_slice(&[105, 6, 116, 209]); // 1641 RPM
            }
            Indexed => {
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

impl Port for Machine {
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
    fn filter_checkpoint(&self, _: u32) -> Option<u32> {
        self.usage
    }
    fn can_restore(&self, preference: &Preference) -> bool {
        !self.live.contains_key(&preference.property())
    }
    fn restore(&mut self, property: (u16, u16), value: u16) -> bool {
        self.live.insert(property, value);
        true
    }
    fn requested(&self, property: (u16, u16)) -> Option<u16> {
        self.live.get(&property).copied()
    }
}

#[test]
fn only_complete_valid_requests_are_restored_and_only_changes_are_written() {
    for layout in [DirectRpm, Indexed] {
        let mut machine = Machine::new(layout);
        let mut records = Records::new(layout);
        let mut expected = machine.image;
        machine.run(&mut records);
        let mut live = BTreeMap::from([((6, 1), 0), ((2, 4), 1)]);
        let (property, value, address, bytes): (_, _, _, &[u8]) = match layout {
            DirectRpm => {
                live.extend([((7, 2), 6), ((9, 3), 1641)]);
                ((9, 3), 1557, 256, &[21, 6, 64, 156])
            }
            Indexed => {
                live.extend([((13, 2), 1), ((9, 11), 7), ((8, 1), 1), ((14, 1), 2)]);
                ((9, 11), 0, 18, &[0])
            }
        };
        assert_eq!(machine.live, live);
        assert!(machine.writes.is_empty());
        assert_eq!(machine.reads, 2 + 2 * live.len());
        machine
            .live
            .extend([(property, value), ((2, 1), 1), ((8, 1), 1)]);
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
        (DirectRpm, 98, &[97][..]),           // invalid CRC
        (DirectRpm, 96, &[9, 41, 145]),       // valid CRC, invalid brightness
        (DirectRpm, 256, &[43, 1, 61, 202]),  // 299 RPM
        (DirectRpm, 256, &[153, 8, 123, 35]), // 2201 RPM
        (Indexed, 11, &[3]),
        (Indexed, 12, &[2]),
        (Indexed, 17, &[3]),
        (Indexed, 18, &[15]),
        (Indexed, 21, &[2]),
        (Indexed, 24, &[0]),
        (Indexed, 24, &[255]),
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
    let mut machine = Machine::new(Indexed);
    let mut records = Records::new(Indexed);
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
        let mut machine = Machine::new(Indexed);
        let mut records = Records::new(Indexed);
        machine.run(&mut records);
        machine.live.insert((9, 11), 8);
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
        machine.live.insert((6, 1), 1);
        machine.run(&mut records);
        assert_eq!(machine.writes.len(), 1);
        assert_eq!(machine.reads, if failure == "write" { 14 } else { 15 });
        assert!(!records.tracking());
    }
}

#[test]
fn pending_transfer_keeps_its_value_and_a_later_request_is_not_lost() {
    let mut machine = Machine::new(Indexed);
    let mut records = Records::new(Indexed);
    machine.run(&mut records);
    machine.live.insert((9, 11), 12);
    machine.pending = true;
    machine.run(&mut records);
    assert!(machine.writes.is_empty());
    machine.live.insert((9, 11), 7);
    machine.pending = false;
    machine.run(&mut records);
    assert_eq!(machine.writes, [(18, [12].to_vec()), (18, [7].to_vec())]);
    assert_eq!(machine.reads, 16);
}

#[test]
fn direct_favorite_includes_both_endpoints_and_rejects_the_neighbours() {
    let mut machine = Machine::new(DirectRpm);
    let mut records = Records::new(DirectRpm);
    machine.run(&mut records);
    for rpm in [299, 300, 2201, 2200] {
        machine.live.insert((9, 3), rpm);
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
    for layout in [DirectRpm, Indexed] {
        let mut machine = Machine::new(layout);
        let mut records = Records::new(layout);
        let fields = if layout == DirectRpm { 4 } else { 6 };
        for step in 1..=2 * fields + 3 {
            assert_eq!(records.step(&mut machine), step == 2 * fields + 3);
        }
        assert_eq!(machine.live.len(), fields);
        machine.live.insert((6, 1), 1);
        for _ in 0..20 {
            assert!(!records.step(&mut machine));
        }
        assert_eq!(machine.writes.len(), 1);
    }
}

#[test]
fn command_on_the_last_startup_read_owns_only_the_requested_setting() {
    for layout in [DirectRpm, Indexed] {
        let mut machine = Machine::new(layout);
        let mut records = Records::new(layout);
        let count = if layout == DirectRpm { 10 } else { 14 };
        for _ in 0..count {
            assert!(!records.step(&mut machine));
        }
        machine.live.insert((2, 4), 0);
        machine.run(&mut records);
        assert_eq!(machine.live[&(2, 4)], 0);
        assert_eq!(machine.live.get(&(6, 1)), Some(&0));
        match layout {
            DirectRpm => {
                assert_eq!(machine.live[&(7, 2)], 6);
                assert_eq!(machine.live[&(9, 3)], 1641);
                assert_eq!(machine.writes, [(160, [0, 0, 0].to_vec())]);
            }
            Indexed => {
                assert_eq!(machine.live[&(9, 11)], 7);
                assert_eq!(machine.live[&(8, 1)], 1);
                assert_eq!(machine.live[&(14, 1)], 2);
                assert_eq!(machine.writes, [(11, [0].to_vec())]);
            }
        }
        assert!(!records.faulted());
        assert_eq!(machine.reads, count + 1);
    }
}

#[test]
fn filter_counter_converts_units_and_checks_readback_before_another_write() {
    for (layout, address, width) in [(DirectRpm, 224, 6), (Indexed, 13, 4)] {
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
        let raw: u32 = if layout == Indexed { 3600 } else { 60 };
        assert_eq!(&bytes[..4], &raw.to_le_bytes());
        if layout == DirectRpm {
            assert_eq!(crc(&bytes[..4]).to_le_bytes(), bytes[4..]);
        }
        machine.image[address] ^= 1;
        machine.usage = Some(7200);
        machine.run(&mut records);
        assert_eq!(machine.writes.len(), 1);
        assert!(!records.tracking());
    }
}

#[test]
fn unrecognized_crc_does_not_replace_preferences_or_authorize_repairs() {
    let mut machine = Machine::new(DirectRpm);
    let mut records = Records::new(DirectRpm);
    machine.run(&mut records);
    assert_eq!(machine.live.len(), 4);
    assert_eq!(machine.usage, None);
    machine.usage = Some(3600);
    machine.run(&mut records);
    assert!(machine.writes.is_empty());
}

#[test]
fn blank_indexed_record_is_replaced_only_on_reset_even_during_boot() {
    for early in [true, false] {
        let mut machine = Machine::new(Indexed);
        machine.image[13..17].fill(255);
        let mut records = Records::new(Indexed);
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
