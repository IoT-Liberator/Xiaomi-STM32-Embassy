//! The gestures of the 3H's two keys (docs/apps/purifier/controls.md), checked through what the MCU
//! reports.

mod harness;
use harness::{
    image::{running_slot, slot_with_host, POWER_WORD},
    sim::{MiioLink, Sim},
};

fn touch(s: &mut Sim, ms: u64) {
    s.touch(true);
    s.run(ms);
    s.touch(false);
}

fn back(s: &mut Sim, ms: u64) {
    s.button(true);
    s.run(ms);
    s.button(false);
}

fn both(s: &mut Sim, ms: u64) {
    s.touch(true);
    s.run(200);
    s.button(true);
    s.run(ms);
    s.button(false);
    s.touch(false);
}

fn should_become(s: &mut Sim, siid: u32, piid: u32, v: &str, failure: &str) {
    if let Err(e) = s.wait_value(siid, piid, v, 1500, 100) {
        panic!("{failure}: {e}");
    }
}

/// `siid piid` was not `value` in any report or read since `since`, nor
/// after 600 ms more.
fn never_was(s: &mut Sim, siid: u32, piid: u32, v: &str, since: u64, failure: &str) {
    s.run(600);
    s.get(siid, piid);
    let values = s.b.host.values_since(siid, piid, since);
    assert!(!values.iter().any(|x| x == v), "{failure}: {values:?}");
}

fn seed_filter_use(s: &mut Sim, used: u32) {
    let mut ee = s.b.ee.borrow_mut();
    for (offset, value) in [(0x0244, used), (0x0298, 3500)] {
        for i in 0..4 {
            ee.poke(offset + i, (value >> (8 * i)) as u8);
        }
    }
}

#[test]
fn a_short_touch_is_the_next_mode() {
    let mut s = running_slot();
    touch(&mut s, 200);
    should_become(&mut s, 2, 5, "1", "short touch did not move Auto to Sleep");
}

#[test]
fn a_touch_held_three_seconds_switches_power() {
    let mut s = running_slot();
    let since = s.now_ms();
    touch(&mut s, 2000);
    never_was(
        &mut s,
        2,
        2,
        "false",
        since,
        "power switched before three seconds",
    );
    touch(&mut s, 3300);
    should_become(
        &mut s,
        2,
        2,
        "false",
        "touch held 3 s did not switch power off",
    );
}

#[test]
fn a_short_back_press_is_the_next_brightness() {
    let mut s = slot_with_host();
    s.establish();
    back(&mut s, 150);
    should_become(&mut s, 6, 1, "1", "short back press did not dim");
}

#[test]
fn the_back_button_held_four_seconds_switches_sound() {
    let mut s = slot_with_host();
    s.establish();
    back(&mut s, 4000);
    should_become(
        &mut s,
        5,
        1,
        "false",
        "back held 4 s did not switch sound off",
    );
}

#[test]
fn both_keys_five_seconds_unlock_the_child_lock() {
    let mut s = slot_with_host();
    s.establish();
    s.change(7, 1, "true");
    should_become(&mut s, 7, 1, "true", "child lock not set");
    let since = s.now_ms();
    touch(&mut s, 200);
    never_was(
        &mut s,
        2,
        5,
        "1",
        since,
        "the child lock let a touch change the mode",
    );
    let since = s.now_ms();
    both(&mut s, 6000);
    should_become(&mut s, 7, 1, "false", "both keys 5 s did not unlock");
    s.wait_event(91, 1, 1500, since).unwrap();
}

#[test]
fn both_keys_fifteen_seconds_restore_the_defaults() {
    let mut s = slot_with_host();
    s.establish();
    s.change(2, 5, "1");
    should_become(&mut s, 2, 5, "1", "mode not set");
    back(&mut s, 150);
    should_become(&mut s, 6, 1, "1", "brightness not set");
    let since = s.now_ms();
    both(&mut s, 15500);
    should_become(&mut s, 2, 5, "0", "factory reset did not restore the mode");
    should_become(
        &mut s,
        6,
        1,
        "0",
        "factory reset did not restore the brightness",
    );
    // As with the original firmware the unit goes off, and stays so after a power cut.
    should_become(
        &mut s,
        2,
        2,
        "false",
        "the unit is on after a factory reset",
    );
    assert_eq!(s.clock(), 0, "the fan runs after a factory reset");
    assert_eq!(
        s.b.ee.borrow().peek(POWER_WORD),
        0,
        "the factory reset did not store off"
    );
    s.wait_line("restore", 3000, since).unwrap();
    // Passing the 5 s mark on the way does not ask for pairing.
    let pairing = s.b.host.events_since(91, 1, since);
    assert!(
        pairing.is_empty(),
        "a factory reset also asked the host to pair"
    );
}

#[test]
fn the_back_button_held_five_seconds_behind_an_open_door_and_a_tap_reset_the_filter() {
    let mut s = slot_with_host();
    seed_filter_use(&mut s, 6_300_000);
    s.establish();
    confirm_filter_reset(&mut s);
}

fn confirm_filter_reset(s: &mut Sim) {
    s.b.set_guard(true);
    s.run(300);
    back(s, 5300);
    s.run(500);
    touch(s, 150);
    s.run(3000);
    should_become(
        s,
        4,
        3,
        "100",
        "filter life not reset after the confirming tap",
    );
    should_become(
        s,
        4,
        5,
        "0",
        "filter hours not reset after the confirming tap",
    );
}

#[test]
fn an_open_door_allows_a_local_filter_reset_but_no_tag_write() {
    use firmware_scenarios::devices::{filter_tag, Password};

    const USED_SECONDS: u32 = 6_300_000;
    let mut s = harness::image::slot_with(|options| options.filter_tag = true);
    seed_filter_use(&mut s, USED_SECONDS);
    let mut tag = filter_tag([0x04, 0x31, 0x41, 0x59, 0x26, 0x53, 0x58], Password::Any);
    tag.set_word(8, USED_SECONDS);
    let rfid = s.b.rfid.clone().expect("reader on the test board");
    rfid.borrow_mut().tag = Some(tag);
    s.establish();
    for _ in 0..400 {
        if rfid.borrow().tag.as_ref().unwrap().reads >= 2 {
            break;
        }
        s.run(10);
    }
    assert!(
        rfid.borrow().tag.as_ref().unwrap().reads >= 2,
        "tag not read"
    );
    s.wait_value(4, 5, "1750", 5000, 100)
        .expect("used filter precondition missing");
    let writes_before = rfid.borrow().tag.as_ref().unwrap().writes.len();
    confirm_filter_reset(&mut s);

    // The local reset stays available while the open contact removes
    // permission to write to the tag.
    let reader = rfid.borrow();
    let tag = reader.tag.as_ref().unwrap();
    assert_eq!(tag.writes.len(), writes_before);
    assert_eq!(tag.word(8), USED_SECONDS);
}

#[test]
fn a_filter_reset_without_the_tap_does_nothing() {
    let mut s = slot_with_host();
    seed_filter_use(&mut s, 6_300_000);
    s.establish();
    let since = s.now_ms();
    s.b.set_guard(true);
    s.run(300);
    back(&mut s, 5300);
    never_was(
        &mut s,
        4,
        3,
        "100",
        since,
        "filter reset without confirmation",
    );
    s.run(6400);
    never_was(
        &mut s,
        4,
        3,
        "100",
        since,
        "filter reset without confirmation",
    );
}

/// A host that never probed service 91 gets the stock `restore` line instead of
/// the event, but not before it had the time to probe: ours takes the line for a
/// factory reset.
#[test]
fn both_keys_held_five_seconds_send_restore_to_a_stock_host() {
    let mut s = slot_with_host();
    s.wait_line("get_down", 4000, 0).unwrap();
    let since = s.now_ms();
    both(&mut s, 6000);
    s.run(2000);
    assert!(
        s.b.host.lines_since("restore", since).is_empty(),
        "restore to an unknown host"
    );
    s.run(28_000);
    both(&mut s, 6000);
    s.wait_line("restore", 3000, since).unwrap();
    assert!(
        s.b.host.events_since(91, 1, since).is_empty(),
        "an unprobed host got event 91 1"
    );
}

#[test]
fn a_motor_fault_needs_local_confirmation_even_after_host_off_and_on() {
    let mut s = running_slot();
    s.run(1000);
    s.b.set_stalled(true);
    s.run(48_000);
    assert_eq!(s.get(91, 3).parse::<u32>().unwrap() & 3, 2);
    s.b.set_stalled(false);
    assert_eq!(s.set(2, 2, "false"), 0);
    assert_eq!(s.set(2, 2, "true"), 0);
    s.run(1500);
    assert_eq!(s.clock(), 0);
    assert_eq!(s.get(91, 3).parse::<u32>().unwrap() & 3, 2);
    touch(&mut s, 3400);
    s.run(500);
    assert_eq!(s.clock(), 0);
    touch(&mut s, 200);
    s.run(2500);
    assert_eq!(s.get(91, 3).parse::<u32>().unwrap() & 3, 0);
    assert!(s.clock() > 0);
}
