//! Header, early vectors and installation of a complete application.
use super::*;

#[test]
fn slot_length() {
    let slot = packed();
    assert_eq!(word(&slot, 4) as usize, slot.len());
    assert!((0x1001..=0x34000).contains(&slot.len()));
}

#[test]
fn checksum_covers_content() {
    let slot = packed();
    assert_ne!(word(&slot, 0), 0);
    assert_eq!(word(&slot, 0), crc(&slot[8..]));
}

#[test]
fn stack_and_reset_point_into_ram_and_slot() {
    let slot = packed();
    let sp = word(&slot, 0x200);
    assert!((RAM + 1..=RAM + RAM_SIZE).contains(&sp));
    assert_eq!(sp % 4, 0);
    let reset = word(&slot, 0x204);
    assert_eq!(reset & 1, 1);
    assert!((VECTOR + 8..PRIMARY + slot.len() as u32).contains(&(reset & !1)));
}

#[test]
fn slot_vectors_reach_only_the_three_early_stubs() {
    let slot = packed();
    let vector = |i: usize| word(&slot, 0x200 + 4 * i);
    let stubs = [vector(1), vector(2), vector(11)];
    assert!((2..7).all(|i| vector(i) == stubs[1]));
    assert!((7..11).chain([13]).all(|i| vector(i) == 0));
    assert!((11..13).chain(14..113).all(|i| vector(i) == stubs[2]));
    for (i, &addr) in stubs.iter().enumerate() {
        assert!(!stubs[..i].contains(&addr));
        assert_eq!(addr & 1, 1);
        assert!((PRIMARY..PRIMARY + slot.len() as u32).contains(&(addr & !1)));
    }
    assert!(stubs.iter().max().unwrap() - stubs.iter().min().unwrap() < 0x80);
}

#[test]
#[ignore = "requires a local 3H flash capture"]
fn primary_enters_without_flash_operations() {
    let m = from_loader(&packed());
    assert!(m.changes.operations.is_empty());
}

#[test]
#[ignore = "requires a local 3H flash capture"]
fn installs_staged_application_and_enters_it() {
    let slot = packed();
    assert_ne!(word(&slot, 0), word(&primary_slot(), 0));
    let mut m = Machine::new(stock(), 0, &primary_slot(), &slot, Host::silent());
    let history = m.follow();
    assert_eq!(history[0].1.erases, [3, 4, 5]);
    assert_eq!(history[0].1.bytes(PRIMARY, SECONDARY), slot.len());
    assert_eq!(history.last().unwrap().0, Exit::Entry);
    assert_eq!(m.pc(), word(&slot, 0x204) & !1);
    assert!(m.matches(PRIMARY, &slot));
}

#[test]
#[ignore = "requires a local 3H flash capture"]
fn only_the_attempt_record_changes_before_stack_restoration() {
    let slot = packed();
    restore_stack(&mut from_loader(&slot), &slot);
}
