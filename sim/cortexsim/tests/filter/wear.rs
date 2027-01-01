//! The 3H's filter use and life (4:5 hours, 4:3 percent) from the EEPROM, and how the air
//! wears the filter.

use crate::harness::{
    image::{slot_with, slot_with_host},
    profile::FIRST_START_MS,
    sim::{MiioLink, Sim},
};
use firmware_scenarios::devices::{filter_tag, Password};
use std::collections::BTreeSet;

fn seed_word(s: &Sim, offset: usize, value: u32) {
    let mut ee = s.b.ee.borrow_mut();
    for (i, b) in value.to_le_bytes().into_iter().enumerate() {
        ee.poke(offset + i, b);
    }
}

fn seed_filter(s: &Sim, used: u32, max: u32) {
    seed_word(s, 0x0244, used);
    seed_word(s, 0x0298, max);
}

/// Runs `duration` ms, reads 4:5 and 4:3 at the end, and returns every
/// value of each since `since` (reports and reads).
fn collect_filter(s: &mut Sim, since: u64, duration: u64) -> (Vec<i64>, Vec<i64>) {
    s.run(duration);
    s.get(4, 5);
    s.get(4, 3);
    let parse = |v: Vec<String>| v.iter().map(|x| x.parse().unwrap()).collect::<Vec<i64>>();
    (
        parse(s.b.host.values_since(4, 5, since)),
        parse(s.b.host.values_since(4, 3, since)),
    )
}

fn only_filter(s: &mut Sim, since: u64, duration: u64, hours: i64, pct: i64, failure: &str) {
    let (h, p) = collect_filter(s, since, duration);
    assert!(!h.is_empty(), "{failure} (no 4:5)");
    let hs: BTreeSet<_> = h.iter().copied().collect();
    let ps: BTreeSet<_> = p.iter().copied().collect();
    assert!(
        hs == BTreeSet::from([hours]) && ps == BTreeSet::from([pct]),
        "{failure} (4:5 {h:?}, 4:3 {p:?})"
    );
}

fn set_manual_level(s: &mut Sim, level: u32) {
    assert_eq!(s.set(2, 5, "3"), 0, "manual mode refused");
    assert_eq!(s.set(2, 4, &level.to_string()), 0, "level refused");
}

/// Wear follows the PM2.5 class of the air, not the fan level: header 0x43
/// frames are reported raw, so `pm` is the value the firmware classifies.
fn wear_window(s: &mut Sim, used: u32, pm: u16, level: u32, early: u64, later: u64) {
    seed_filter(s, used, 3500);
    s.b.pms.borrow_mut().header = 0x43;
    s.b.pms.borrow_mut().pm25 = pm;
    s.establish();
    set_manual_level(s, level);
    let (h, p) = collect_filter(s, 0, early);
    assert!(h.contains(&100), "initial hour missing");
    assert!(p.contains(&97), "initial life missing");
    assert!(!h.contains(&101), "the next hour came too early");
    let since = s.now_ms();
    let (h, _) = collect_filter(s, since, later);
    assert!(h.contains(&101), "next hour missing");
}

pub fn stored_filter_values_are_reported() {
    let mut s = slot_with_host();
    seed_filter(&s, 360_000, 3500);
    s.establish();
    only_filter(&mut s, 0, 3000, 100, 97, "stored values missing");
}

pub fn a_counter_accepts_the_first_tag_when_its_use_is_greater() {
    for (stored, used, hours, percent) in [
        (None, 0, 0, 100),
        (None, 360_000, 100, 97),
        (Some(0), 1_800_000, 500, 85),
    ] {
        let mut s = slot_with(|o| o.filter_tag = true);
        if let Some(stored) = stored {
            seed_filter(&s, stored, 3500);
        }
        s.b.rfid
            .as_ref()
            .unwrap()
            .borrow_mut()
            .tag
            .as_mut()
            .unwrap()
            .set_word(8, used);
        s.establish();
        if stored.is_some() {
            // A valid EEPROM counter may be published before the first
            // authenticated tag read. Once adopted, the tag's usage wins.
            let (reported_hours, reported_life) = collect_filter(&mut s, 0, 5000);
            for (values, initial, adopted) in
                [(reported_hours, 0, hours), (reported_life, 100, percent)]
            {
                assert_eq!(values.last(), Some(&adopted), "tag usage was not reported");
                assert!(values.iter().all(|&v| v == initial || v == adopted));
                assert!(!values.windows(2).any(|p| p == [adopted, initial]));
            }
        } else {
            only_filter(
                &mut s,
                0,
                5000,
                hours,
                percent,
                "erased counter was reported as filter use",
            );
        }
        assert!(
            s.b.host.events_since(9, 1, 0).is_empty(),
            "false spent-filter event"
        );
    }
}

pub fn an_erased_counter_without_a_tag_still_counts_machine_runtime() {
    let mut s = slot_with_host();
    seed_word(&s, 0x0048, 0);
    s.establish();
    // Cross a 300-second save boundary with no source of filter use.
    s.run(5000);
    let scans = s.b.rfid.as_ref().unwrap().borrow().field_on_count;
    s.run(305_000);
    assert!(
        s.b.rfid.as_ref().unwrap().borrow().field_on_count > scans,
        "missing periodic tag scan"
    );
    s.property(4, 5, "-4004");
    s.property(4, 3, "-4004");
    assert!(s.b.host.events_since(9, 1, 0).is_empty());
    let ee = s.b.ee.borrow();
    assert_eq!(&ee.memory[0x0048..0x004c], &300u32.to_le_bytes());
    assert_eq!(&ee.memory[0x0244..0x0248], &[0xff; 4]);
}

pub fn a_new_tag_cannot_roll_back_a_valid_counter_without_a_saved_uid() {
    let mut s = slot_with(|o| o.filter_tag = true);
    seed_filter(&s, 360_000, 3500);
    s.b.rfid
        .as_ref()
        .unwrap()
        .borrow_mut()
        .tag
        .as_mut()
        .unwrap()
        .set_word(8, 0);
    s.establish();
    only_filter(&mut s, 0, 5000, 100, 97, "valid use rolled back");
    assert_eq!(
        &s.b.ee.borrow().memory[0x0244..0x0248],
        &360_000u32.to_le_bytes()
    );
}

pub fn heavy_air_wears_at_twice_the_rate() {
    let mut s = slot_with_host();
    // PM2.5 200 is above 150. The first second, before a reading, counts
    // light: shorter than the early-window margin. The lowest level shows
    // the fan speed does not decide the class.
    wear_window(&mut s, 363_580, 200, 1, 7000, 7000);
}

pub fn medium_air_wears_at_one_and_a_half_times_the_rate() {
    let mut s = slot_with_host();
    // PM2.5 100 is above the light wear limit of 55 and at most 150.
    wear_window(&mut s, 363_570, 100, 2, 16_000, 8000);
}

pub fn clean_air_wears_at_the_base_rate() {
    let mut s = slot_with_host();
    // PM2.5 20 at the highest level: still light.
    wear_window(&mut s, 363_590, 20, 3, 7000, 7000);
}

pub fn a_stopped_fan_does_not_wear_the_filter() {
    let mut s = slot_with_host();
    seed_filter(&s, 363_590, 3500);
    s.establish();
    // Complete the initial settings read before exercising an operator change.
    s.run(FIRST_START_MS);
    assert!(s.clock() > 0, "the fan never ran before switch-off");
    assert_eq!(s.set(2, 2, "false"), 0, "power off refused");
    let (h, _) = collect_filter(&mut s, 0, 20_000);
    assert!(h.contains(&100), "initial hour missing");
    assert!(!h.contains(&101), "the filter wore while the unit was off");
    s.b.set_guard(true);
    assert_eq!(s.set(2, 2, "true"), 0, "power on refused");
    let since = s.now_ms();
    let (h, _) = collect_filter(&mut s, since, 20_000);
    assert!(!h.contains(&101), "the filter wore with the door open");
    // Two-sided: with the door closed again the same demand does wear the filter.
    s.b.set_guard(false);
    let since = s.now_ms();
    let (h, _) = collect_filter(&mut s, since, 16_000);
    assert!(h.contains(&101), "no wear after the door closed");
}

pub fn an_unrecognised_eeprom_gives_no_filter_values() {
    let mut s = slot_with_host();
    s.b.ee.borrow_mut().blank();
    s.establish();
    s.run(5000);
    assert_eq!(s.get(4, 5), "-4004", "4:5 has a value");
    assert_eq!(s.get(4, 3), "-4004", "4:3 has a value");
}

pub fn an_out_of_range_filter_life_falls_back_to_the_default() {
    let mut s = slot_with_host();
    seed_filter(&s, 1_260_000, 0);
    s.establish();
    only_filter(&mut s, 0, 3000, 350, 90, "default life missing");
}

pub fn an_exhausted_filter_reports_zero() {
    let mut s = slot_with_host();
    seed_filter(&s, 7_203_600, 2000);
    s.establish();
    only_filter(&mut s, 0, 3000, 2001, 0, "exhausted life missing");
    assert_eq!(
        s.b.host.events_since(9, 1, 0).len(),
        1,
        "missing or repeated spent-filter event"
    );
}

pub fn requires_current_readable_tag_to_set_use() {
    let mut s = slot_with(|o| o.filter_tag = true);
    let reader = s.b.rfid.clone().unwrap();
    s.establish();
    s.run(FIRST_START_MS);
    assert_eq!(s.set(9, 2, "10"), 0);
    s.run(2000);
    s.property(9, 2, "10");

    s.b.set_guard(true);
    s.run(200);
    let mut tag = reader.borrow_mut().tag.take().unwrap();
    assert_eq!(s.set(9, 2, "20"), -4002, "open with no tag");
    s.b.set_guard(false);
    s.run(2000);
    assert_eq!(s.set(9, 2, "20"), -4002, "closed with no tag");

    s.b.set_guard(true);
    s.run(200);
    let password = core::mem::replace(&mut tag.password, Password::Fixed([1, 2, 3, 4]));
    reader.borrow_mut().tag = Some(tag);
    s.b.set_guard(false);
    s.run(2000);
    assert_eq!(s.set(9, 2, "20"), -4002, "UID read but use page refused");
    s.property(9, 2, "10");

    s.b.set_guard(true);
    s.run(200);
    reader.borrow_mut().tag.as_mut().unwrap().password = password;
    s.b.set_guard(false);
    s.run(2000);
    assert_eq!(s.set(9, 2, "20"), 0, "same tag becomes readable again");
    s.run(2000);
    s.property(9, 2, "20");
}

pub fn compares_a_returning_tag_after_an_unreadable_replacement() {
    let mut s = slot_with(|o| o.filter_tag = true);
    let reader = s.b.rfid.clone().unwrap();
    seed_filter(&s, 3600, 3500);
    reader.borrow_mut().tag.as_mut().unwrap().set_word(8, 3600);
    s.establish();
    s.run(FIRST_START_MS);
    assert_eq!(s.set(2, 2, "false"), 0);
    s.property(4, 5, "1");

    s.b.set_guard(true);
    s.run(200);
    let mut original = reader.borrow_mut().tag.take().unwrap();
    let replacement = filter_tag([4, 17, 18, 19, 20, 21, 22], Password::Fixed([1, 2, 3, 4]));
    reader.borrow_mut().tag = Some(replacement);
    s.b.set_guard(false);
    s.run(2000);
    assert_eq!(s.set(9, 2, "3"), -4002);

    s.b.set_guard(true);
    s.run(200);
    original.set_word(8, 7200);
    reader.borrow_mut().tag = Some(original);
    s.b.set_guard(false);
    s.run(2000);
    assert_eq!(reader.borrow().tag.as_ref().unwrap().word(8), 7200);
    s.property(4, 5, "2");
    let ee = s.b.ee.borrow();
    assert_eq!(
        u32::from_le_bytes(core::array::from_fn(|i| ee.peek(0x0244 + i))),
        7200
    );
}

pub fn recovers_an_interrupted_filter_binding_from_its_tag() {
    let mut s = slot_with(|o| o.filter_tag = true);
    let reader = s.b.rfid.clone().unwrap();
    let mut tag = reader.borrow_mut().tag.take().unwrap();
    tag.set_word(8, 36_000);
    let uid = tag.uid();
    seed_filter(&s, 360_000, 3500);
    s.b.ee.borrow_mut().poke(0x0407, 0);
    s.establish();
    s.run(FIRST_START_MS);
    s.property(4, 5, "-4004");

    s.b.set_guard(true);
    s.run(200);
    reader.borrow_mut().tag = Some(tag);
    s.b.set_guard(false);
    s.run(3000);
    s.property(4, 5, "10");
    let memory = s.b.ee.borrow();
    assert_eq!(
        (0..7)
            .map(|offset| memory.peek(0x0400 + offset))
            .collect::<Vec<_>>(),
        uid
    );
    assert_eq!(memory.peek(0x0407), 0x5a);
}
