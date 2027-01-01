//! The filter tag, reader and accounting, including faults and recovery.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use cortexsim_core::soc::{Context, I2cDevice};
use cortexsim_core::system::System;
use firmware_scenarios::devices::{filter_tag, Clrc663, Ntag, Password};

use crate::harness::{
    image::{transfer_with, transfer_with_tag},
    profile::expected,
    sim::{MiioLink, Sim},
};

/// With or without a reader, reach the requested Favorite speed. The 4
/// and 4 Pro drives alone require a half second at minimum on startup.
pub fn favorite_speed_does_not_depend_on_the_reader() {
    let id = crate::harness::image::reference_board_id();
    let motor = expected(id);
    let ids = motor.ids();
    let level = motor.top_favorite.to_string();
    let (minimum_hz, maximum_rpm) = motor.favorite_limits();
    for (reader, tag) in [(false, false), (true, true)] {
        let mut s = transfer_with(id, |o| (o.reader, o.filter_tag) = (reader, tag));
        s.establish();
        assert_eq!(s.set(2, 1, "false"), 0);
        assert_eq!(s.set(ids.favorite.0, ids.favorite.1, &level), 0);
        assert_eq!(s.set(ids.mode.0, ids.mode.1, "2"), 0);
        s.run(700);
        assert_eq!(s.clock(), 0);

        s.b.host
            .queue
            .push_back("down set_properties 2 1 true".into());
        for _ in 0..200 {
            s.run(5);
            if s.clock() > 0 {
                break;
            }
        }
        assert!(s.clock() > 0, "missing fan clock after power-on");
        if s.is_4_or_4_pro() {
            assert!(
                s.clock().abs_diff(minimum_hz) <= 1,
                "{id} did not start at minimum"
            );
            for _ in 0..94 {
                s.run(5);
                assert!(
                    s.clock().abs_diff(minimum_hz) <= 1,
                    "{id} accelerated early"
                );
            }
        }
        s.run(700);
        if s.is_4_or_4_pro() {
            s.property(9, 4, &maximum_rpm.to_string());
        }
        assert!(
            s.clock()
                .abs_diff(maximum_rpm / crate::harness::profile::RPM_PER_HZ)
                <= 1,
            "{id} did not reach Favorite"
        );
    }
}

/// Missing and unreadable tags remain visible in telemetry without limiting
/// the motor in either Auto or Favorite.
pub fn tag_authentication_changes_accounting_not_motor_speed() {
    let id = crate::harness::image::reference_board_id();
    let motor = expected(id);
    let ids = motor.ids();
    let level = motor.top_favorite.to_string();
    let (_, maximum_rpm) = motor.favorite_limits();
    for (tag, wrong) in [(true, false), (false, false), (true, true)] {
        let mut s = transfer_with_tag(id, |o| o.filter_tag = tag);
        {
            let mut sensor = s.b.pms.borrow_mut();
            sensor.header = 0x44;
            sensor.pm25 = 180;
        }
        if wrong {
            s.b.rfid
                .as_ref()
                .unwrap()
                .borrow_mut()
                .tag
                .as_mut()
                .unwrap()
                .password = Password::Fixed([1, 2, 3, 4]);
        }
        let fits = tag && !wrong;
        s.establish();
        s.set(2, 1, "true");
        s.run(25_000);
        if s.is_4_or_4_pro() {
            s.property(2, 2, if fits { "0" } else { "4" });
        }
        for mode in ["0", "2"] {
            assert_eq!(s.set(ids.favorite.0, ids.favorite.1, &level), 0);
            assert_eq!(s.set(ids.mode.0, ids.mode.1, mode), 0);
            s.run(1500);
            if s.is_4_or_4_pro() {
                s.property(9, 4, &maximum_rpm.to_string());
            }
            assert!(
                s.clock()
                    .abs_diff(maximum_rpm / crate::harness::profile::RPM_PER_HZ)
                    <= 1,
                "{id} mode {mode}: wrong motor clock"
            );
        }
        s.property(ids.life.0, ids.life.1, if fits { "100" } else { "-4004" });
        if s.is_4_or_4_pro() {
            s.property(4, 4, if fits { "291" } else { "-4004" });
        }
    }
}

/// The tag's UID and description, as read and as reported.
pub fn describes_its_filter() {
    let id = crate::harness::image::reference_board_id();
    let mut s = transfer_with_tag(id, |_| {});
    let pages = [
        [0xA1, 0x02, 0x0C, 0xFF],
        *b"0011",
        [0x17, 0x0B, 0x05, 0x00],
        [0, 1, 0xFE, 0x20],
    ];
    s.b.rfid
        .as_ref()
        .unwrap()
        .borrow_mut()
        .tag
        .as_mut()
        .unwrap()
        .pages[4..8]
        .copy_from_slice(&pages);
    s.establish();
    s.run(2000);
    let uid =
        s.b.rfid
            .as_ref()
            .unwrap()
            .borrow()
            .tag
            .as_ref()
            .unwrap()
            .uid();
    let service = tag_service(id);
    identity(&mut s, uid);
    // Elite exposes a decimal product only. Smartmi reads each page
    // backwards. The 4 Pro substitutes the decimal product for page 5.
    let fields = match id {
        "meb1" => [None, Some("11"), None, None],
        "za1" => [
            Some("ff:c:2:a1"),
            Some("31:31:30:30"),
            Some("0:5:b:17"),
            Some("20:fe:1:0"),
        ],
        "mb5" => [
            Some("a1:2:c:ff"),
            Some("30:30:31:31"),
            Some("17:b:5:0"),
            Some("0:1:fe:20"),
        ],
        "vb4" => [
            Some("a1:2:c:ff"),
            Some("11"),
            Some("17:b:5:0"),
            Some("0:1:fe:20"),
        ],
        _ => unreachable!(),
    };
    for (piid, field) in (2..=5).zip(fields) {
        let expected = field.map_or_else(|| "-4001".to_string(), |v| format!("\"{v}\""));
        s.property(service, piid, &expected);
    }
    assert_eq!(s.set(service, 3, "5"), -4003);
    let sent = crate::harness::miio::reported_properties(&s.b.host.lines);
    let announced = |piid| sent.iter().any(|(key, _)| *key == (service, piid));
    assert_eq!(announced(1), s.is_4_or_4_pro());
    if s.is_4_or_4_pro() {
        assert!(sent.contains(&((service, 1), quoted_uid(id, uid))));
    }
    assert_eq!(announced(3), id == "vb4");
    if id == "vb4" {
        assert!(sent.contains(&((service, 3), "\"11\"".to_string())));
    }
    for quiet in [2, 4, 5] {
        assert!(
            !announced(quiet),
            "unexpected notification for {service}:{quiet}"
        );
    }
    // Other filters, then none. Each byte is a decimal place, 0 if no digit.
    for (page, number, bytes, reversed) in [
        (*b"0050", "50", "30:30:35:30", "30:35:30:30"),
        (*b"\0\x0073", "73", "0:0:37:33", "33:37:0:0"),
        (*b"73\0\0", "7300", "37:33:0:0", "0:0:33:37"),
        ([1, 2, 3, 4], "0", "1:2:3:4", "4:3:2:1"),
    ] {
        s.b.set_guard(true);
        s.run(500);
        s.b.rfid
            .as_ref()
            .unwrap()
            .borrow_mut()
            .tag
            .as_mut()
            .unwrap()
            .pages[5] = page;
        s.b.set_guard(false);
        s.run(3000);
        let value = match id {
            "mb5" => bytes,
            "za1" => reversed,
            _ => number,
        };
        s.property(service, 3, &format!("\"{value}\""));
    }
    s.b.set_guard(true);
    s.run(500);
    s.b.rfid.as_ref().unwrap().borrow_mut().tag = None;
    s.b.set_guard(false);
    s.run(3000);
    identity(&mut s, [0; 7]);
    for (piid, field) in (2..=5).zip(fields) {
        if field.is_some() {
            let decimal = piid == 3 && matches!(id, "meb1" | "vb4");
            s.property(service, piid, if decimal { "\"0\"" } else { "\"0:0:0:0\"" });
        }
    }
}

/// Start close to the next whole hour so the MIIO reading observes the
/// weighted charge independently of the five-minute write-back timer.
fn seeded_filter(pm25: u16, coarse: u16, used: u32) -> Sim {
    let id = crate::harness::image::reference_board_id();
    let s = transfer_with_tag(id, |_| {});
    {
        let mut sensor = s.b.pms.borrow_mut();
        sensor.header = 0x44;
        sensor.pm25 = pm25;
        sensor.words[0] = coarse;
        sensor.words[9] = 0;
    }
    s.b.rfid
        .as_ref()
        .unwrap()
        .borrow_mut()
        .tag
        .as_mut()
        .unwrap()
        .set_word(8, used);
    s
}

fn next_hour(pm25: u16, coarse: u16, after_s: u64) {
    let mut s = seeded_filter(pm25, coarse, 3600 - 48);
    s.establish();
    assert_eq!(s.set(2, 1, "true"), 0);
    s.run((after_s - 4) * 1000);
    assert!(s.clock() > 0);
    hours(&mut s, "0");
    s.run(8000);
    hours(&mut s, "1");
    assert!(s
        .b
        .rfid
        .as_ref()
        .unwrap()
        .borrow()
        .tag
        .as_ref()
        .unwrap()
        .writes
        .is_empty());
}

pub fn clean_air_wears_at_the_base_rate() {
    next_hour(10, 8, 48);
}

pub fn heavy_air_wears_at_twice_the_rate() {
    next_hour(180, 8, 24);
}

pub fn a_coarse_index_can_drive_wear_without_high_fine_particles() {
    next_hour(10, 60, 24);
}

pub fn an_exhausted_filter_reports_zero() {
    let mut s = seeded_filter(10, 8, 10_000 * 3600);
    s.establish();
    s.run(2000);
    let (siid, piid) = expected(s.id).ids().life;
    s.property(siid, piid, "0");
    hours(&mut s, "10000");
}

pub fn hours_can_only_be_written_to_the_current_tag() {
    let mut s = seeded_filter(10, 8, 3 * 3600);
    let reader = s.b.rfid.clone().unwrap();
    let (siid, piid) = expected(s.id).set_filter_hours;
    s.establish();
    s.run(2000);
    hours(&mut s, "3");
    s.b.set_guard(true);
    s.run(250);
    let old = reader.borrow_mut().tag.take().unwrap();
    s.b.set_guard(false);
    s.run(3500);
    hours(&mut s, "-4004");
    assert_eq!(s.set(siid, piid, "70"), -4004);

    let mut tag = filter_tag([4, 17, 18, 19, 20, 21, 22], Password::Any);
    tag.set_word(8, 5 * 3600);
    reader.borrow_mut().tag = Some(tag);
    s.run(7000);
    hours(&mut s, "5");
    assert!(reader.borrow().tag.as_ref().unwrap().writes.is_empty());
    assert_eq!(s.set(siid, piid, "11"), 0);
    s.run(2000);
    hours(&mut s, "11");
    assert_eq!(reader.borrow().tag.as_ref().unwrap().word(8), 11 * 3600);
    assert_eq!(old.word(8), 3 * 3600);
}

pub fn counts_the_filter_on_its_tag() {
    // The same H44 frame puts every product in the 1.5× wear band.
    let mut s = seeded_filter(86, 8, 7200);
    let id = s.id;
    let reader = s.b.rfid.clone().unwrap();
    let used = || reader.borrow().tag.as_ref().unwrap().word(8);
    s.establish();
    s.set(2, 1, "true");
    s.run(3000);
    hours(&mut s, "2");
    s.run(290_000);
    assert_eq!(used(), 7200, "written too early");
    s.run(15_000);
    // 1.5 a second in this air, but the first seconds without a reading.
    let now = used();
    assert!((7640..=7651).contains(&now), "{now}");
    let r = reader.borrow();
    let writes = &r.tag.as_ref().unwrap().writes;
    assert_eq!(
        writes.iter().map(|w| w.0).collect::<Vec<_>>(),
        [8],
        "one page, once"
    );
    assert!(!r.field_on());
    drop(r);
    // Another filter counts from what its tag says.
    s.b.set_guard(true);
    s.run(200);
    let uid = [4, 17, 18, 19, 20, 21, 22];
    let mut tag = filter_tag(uid, Password::Any);
    tag.set_word(8, 3600 * 700);
    reader.borrow_mut().tag = Some(tag);
    s.b.set_guard(false);
    s.run(1500);
    let (life_piid, remaining) = match id {
        "meb1" => (1, "92"),
        "za1" => (3, "80"),
        _ => (1, "90"),
    };
    s.property(4, life_piid, remaining);
    hours(&mut s, "700");
    identity(&mut s, uid);
}

/// Out of reach without an opened door, past the time of a write.
pub fn leaves_a_silent_tag_alone() {
    let id = crate::harness::image::reference_board_id();
    let mut s = transfer_with_tag(id, |_| {});
    let reader = s.b.rfid.clone().unwrap();
    s.establish();
    s.set(2, 1, "true");
    s.run(200_000);
    let tag = reader.borrow_mut().tag.take();
    let before = reader.borrow().transceives;
    s.run(150_000);
    let tried = reader.borrow().transceives - before;
    assert!((1..=3).contains(&tried), "{tried} frames");
    assert!(!reader.borrow().field_on());
    // The filter is not missing, and its use goes on.
    s.property(2, 2, "0");
    reader.borrow_mut().tag = tag;
    s.run(280_000);
    let r = reader.borrow();
    let used = r.tag.as_ref().unwrap().word(8);
    assert!((890..=920).contains(&used), "{used}");
    assert!(!r.field_on());
}

/// The filter tag's reader, silent while it hangs.
struct Hanging {
    reader: Rc<RefCell<Clrc663>>,
    hangs: Rc<Cell<bool>>,
    refused: Rc<Cell<u32>>,
}
impl I2cDevice for Hanging {
    fn start(&mut self, ctx: &dyn Context, read: bool) -> bool {
        if self.hangs.get() {
            self.refused.set(self.refused.get() + 1);
            return false;
        }
        self.reader.borrow_mut().start(ctx, read)
    }
    fn write(&mut self, ctx: &dyn Context, byte: u8) -> bool {
        self.reader.borrow_mut().write(ctx, byte)
    }
    fn read(&mut self, ctx: &dyn Context) -> u8 {
        self.reader.borrow_mut().read(ctx)
    }
    fn stop(&mut self, ctx: &dyn Context) {
        self.reader.borrow_mut().stop(ctx);
    }
}

pub(super) fn interrupt_reader(
    sys: &System,
    reader: Rc<RefCell<Clrc663>>,
) -> (Rc<Cell<bool>>, Rc<Cell<u32>>) {
    let (hangs, refused) = (Rc::new(Cell::new(false)), Rc::new(Cell::new(0)));
    let mut attached = 0;
    for bus in sys.p.soc.i2c_devs.borrow_mut().iter_mut() {
        for (_, device) in bus.iter_mut().filter(|(address, _)| *address == 0x28) {
            *device = Rc::new(RefCell::new(Hanging {
                reader: reader.clone(),
                hangs: hangs.clone(),
                refused: refused.clone(),
            }));
            attached += 1;
        }
    }
    assert_eq!(attached, 1, "one simulated CLRC663");
    (hangs, refused)
}

pub fn resets_a_hanging_reader() {
    let id = crate::harness::image::reference_board_id();
    let (life_service, life_field) = expected(id).ids().life;
    // A hang that a reset ends, one that it does not, and one with a door.
    for (cured, door) in [(true, false), (false, false), (true, true)] {
        let mut s = transfer_with_tag(id, |_| {});
        let reader = s.b.rfid.clone().unwrap();
        let (hangs, refused) = interrupt_reader(&s.b.mcu.sys, reader.clone());
        let reset = s.b.product.reader_reset;
        let used = || reader.borrow().tag.as_ref().unwrap().word(8);
        // Fine steps: the reset pulse takes 10 ms.
        let watch = |s: &mut Sim, ms: u64| {
            for _ in 0..ms / 5 {
                s.run(5);
                if cured && s.level(reset) {
                    hangs.set(false);
                }
            }
        };
        s.establish();
        s.set(2, 1, "true");
        s.run(3000);
        hangs.set(true);
        if door {
            s.b.set_guard(true);
            s.run(300);
            s.b.set_guard(false);
            watch(&mut s, 1500);
            assert!(!hangs.get());
            s.property(life_service, life_field, "100");
            s.property(2, 2, "0");
            continue;
        }
        s.run(290_000);
        assert_eq!(used(), 0);
        watch(&mut s, 15_000);
        // Written at once after the reset, or left for the next time.
        assert_eq!(used() > 400, cured, "{}", used());
        assert_eq!(hangs.get(), !cured);
        s.property(2, 2, "0");
        s.property(life_service, life_field, "100");
        let before = refused.get();
        s.run(20_000);
        assert!(
            refused.get() <= before,
            "no search: {} starts refused",
            refused.get() - before
        );
        assert!(!reader.borrow().field_on());
        if !cured {
            // The first write crossed a bus outage. A known filter keeps
            // accruing wear and must receive the full charge at the next
            // five-minute boundary without another door edge.
            assert!(before > 0, "the reader never refused a transfer");
            hangs.set(false);
            s.run(290_000);
            assert!((890..=920).contains(&used()), "delayed wear: {}", used());
            assert_eq!(reader.borrow().tag.as_ref().unwrap().writes.len(), 1);
            assert!(!reader.borrow().field_on());
            assert!(s.clock() > 0);
        }
    }
}

fn hours(s: &mut Sim, expected: &str) {
    let (service, field) = crate::harness::profile::expected(s.id).ids().hours;
    s.property(service, field, expected);
}

fn tag_service(id: &str) -> u32 {
    if id == "za1" {
        14
    } else {
        12
    }
}

fn quoted_uid(id: &str, uid: [u8; 7]) -> String {
    let text = if id == "meb1" {
        uid.into_iter()
            .map(|b| format!("{b:02X}"))
            .collect::<Vec<_>>()
            .join(":")
    } else {
        uid.into_iter()
            .rev()
            .map(|b| format!("{b:x}"))
            .collect::<Vec<_>>()
            .join(":")
    };
    format!("\"{text}\"")
}

fn identity(s: &mut Sim, uid: [u8; 7]) {
    s.property(tag_service(s.id), 1, &quoted_uid(s.id, uid));
}

pub fn does_not_wear_while_powered_off() {
    let id = crate::harness::image::reference_board_id();
    let mut s = transfer_with_tag(id, |_| {});
    let reader = s.b.rfid.clone().unwrap();
    reader.borrow_mut().tag.as_mut().unwrap().set_word(8, 7190);
    s.establish();
    assert_eq!(s.set(2, 1, "false"), 0);
    s.run(3000);
    assert_eq!(s.clock(), 0);
    hours(&mut s, "1");
    s.run(24_000);
    hours(&mut s, "1");
    assert_eq!(reader.borrow().tag.as_ref().unwrap().word(8), 7190);
    assert_eq!(s.set(2, 1, "true"), 0);
    s.run(24_000);
    assert!(s.clock() > 0);
    hours(&mut s, "2");
}

pub fn finds_a_new_tag_after_failed_scans() {
    let id = crate::harness::image::reference_board_id();
    let mut s = transfer_with_tag(id, |_| {});
    let reader = s.b.rfid.clone().unwrap();
    reader.borrow_mut().tag.as_mut().unwrap().set_word(8, 7200);
    s.establish();
    s.run(2000);
    hours(&mut s, "2");
    s.b.set_guard(true);
    s.run(250);
    reader.borrow_mut().tag = None;
    s.b.set_guard(false);
    s.run(3500);
    hours(&mut s, "-4004");
    assert!(!reader.borrow().field_on());

    let uid = [4, 17, 18, 19, 20, 21, 22];
    let mut tag = filter_tag(uid, Password::Any);
    tag.set_word(8, 32_400);
    reader.borrow_mut().tag = Some(tag);
    // No door edge: the missing-tag search has to find the replacement.
    s.run(7000);
    identity(&mut s, uid);
    hours(&mut s, "9");
    assert!(!reader.borrow().field_on());
}

pub fn retries_after_the_selected_tag_is_replaced() {
    let id = crate::harness::image::reference_board_id();
    let mut s = transfer_with_tag(id, |_| {});
    let reader = s.b.rfid.clone().unwrap();
    reader.borrow_mut().tag.as_mut().unwrap().set_word(8, 7200);
    s.establish();
    s.run(2000);
    s.b.set_guard(true);
    s.run(250);
    let before = reader.borrow().transceives;
    s.b.set_guard(false);
    // REQA and two pairs of anticollision/SELECT exchanges select a seven-byte UID.
    for _ in 0..2000 {
        s.run(1);
        if reader.borrow().transceives - before >= 5 {
            break;
        }
    }
    assert_eq!(
        reader.borrow().transceives - before,
        5,
        "stop at the second SELECT"
    );

    let uid = [4, 25, 26, 27, 28, 29, 30];
    let mut tag = filter_tag(uid, Password::Any);
    tag.set_word(8, 52_200);
    reader.borrow_mut().tag = Some(tag);
    s.run(7000);
    identity(&mut s, uid);
    hours(&mut s, "14");
    let r = reader.borrow();
    let tag = r.tag.as_ref().unwrap();
    assert_eq!(tag.word(8), 52_200);
    assert!(tag.writes.is_empty());
}

pub fn reads_again_when_the_reader_answers() {
    let id = crate::harness::image::reference_board_id();
    let mut s = transfer_with_tag(id, |_| {});
    s.b.rfid
        .as_ref()
        .unwrap()
        .borrow_mut()
        .tag
        .as_mut()
        .unwrap()
        .set_word(8, 7200);
    let (hangs, refused) = interrupt_reader(&s.b.mcu.sys, s.b.rfid.clone().unwrap());
    hangs.set(true);
    s.establish();
    s.run(2500);
    assert!(refused.get() > 0);
    hours(&mut s, "-4004");
    assert_eq!(s.set(2, 1, "true"), 0);
    s.run(1000);
    assert!(s.clock() > 0, "the reader does not own motor control");

    hangs.set(false);
    s.run(7000);
    hours(&mut s, "2");
    assert!(!s.b.rfid.as_ref().unwrap().borrow().field_on());
}

/// The 3H scans again on door closure. A missing reader must not block
/// other devices on I2C1 or allow writes through a stale tag identity.
pub fn closing_the_door_recovers_a_silent_reader() {
    let mut s = crate::harness::image::slot_with(|o| o.filter_tag = true);
    let (hangs, refused) = interrupt_reader(&s.b.mcu.sys, s.b.rfid.clone().unwrap());
    hangs.set(true);
    s.establish();
    s.run(crate::harness::profile::FIRST_START_MS);
    assert!(refused.get() > 0);
    assert_eq!(
        s.get(91, 3).parse::<u32>().unwrap() & 32,
        0,
        "storage fault"
    );
    assert!(s.clock() > 0);
    assert_eq!(s.set(9, 2, "10"), -4002);
    s.b.set_guard(true);
    s.run(200);
    hangs.set(false);
    s.b.set_guard(false);
    s.run(2000);
    assert_eq!(s.set(9, 2, "10"), 0);
    s.run(2000);
    s.property(9, 2, "10");
}

/// A reader that returns after startup must recover without a door edge.
pub fn slot_reader_recovers_without_a_door_edge() {
    let mut s = crate::harness::image::slot_with(|o| o.filter_tag = true);
    let (silent, refused) = interrupt_reader(&s.b.mcu.sys, s.b.rfid.clone().unwrap());
    silent.set(true);
    s.establish();
    s.run(crate::harness::profile::FIRST_START_MS);
    assert!(refused.get() > 0);
    assert!(s.clock() > 0);
    assert_eq!(s.set(9, 2, "10"), -4002);

    silent.set(false);
    s.run(7000);
    assert_eq!(s.set(9, 2, "10"), 0, "reader recovery required a door edge");
    s.run(2000);
    s.property(9, 2, "10");
    assert!(!s.b.rfid.as_ref().unwrap().borrow().field_on());
}

/// On the 3H the reader shares the storage bus. Verify the reset pin at
/// both ends of startup as well as the actual reader transactions.
pub fn the_reader_reset_pin_is_released_before_bus_access() {
    let mut s = crate::harness::image::slot_with(|options| options.filter_tag = true);
    s.run(5);
    assert!(s.pin_out(1, 8), "PB8 was not driven high at startup");
    s.establish();

    for _ in 0..400 {
        if s.log_contains("rfid: tag") {
            assert!(!s.pin_out(1, 8), "PB8 was left high");
            let reader = s.b.rfid.as_ref().unwrap().borrow();
            assert_eq!(reader.nacked_starts, 0, "reader addressed during reset");
            assert_eq!(reader.resets, 1, "expected one soft reset at startup");
            return;
        }
        s.run(10);
    }
    panic!("reader did not report a tag within 4 s of the link handshake");
}

/// Authentication failure may lead to another scan. It must never give
/// the firmware access to the rejected tag's protected pages.
pub fn a_rejected_tag_is_not_read_or_written() {
    let mut s = crate::harness::image::slot_with(|options| options.filter_tag = true);
    let reader = s.b.rfid.clone().unwrap();
    {
        let mut reader = reader.borrow_mut();
        let tag = reader.tag.as_mut().expect("synthetic tag");
        tag.password = Password::Fixed([1, 2, 3, 4]);
        tag.set_word(8, 777);
    }
    s.establish();

    for _ in 0..400 {
        if reader.borrow().tag.as_ref().unwrap().failed_auths != 0 {
            assert_eq!(reader.borrow().tag.as_ref().unwrap().failed_auths, 1);
            // Give the normal retry path a chance to run as well.
            s.run(1000);
            let r = reader.borrow();
            let tag = r.tag.as_ref().unwrap();
            assert_eq!(tag.reads, 0, "protected page read without authentication");
            assert!(tag.writes.is_empty(), "rejected tag was written");
            assert_eq!(tag.word(8), 777);
            return;
        }
        s.run(10);
    }
    panic!("reader did not reject the synthetic tag within 4 s of the link handshake");
}

/// A reader without a tag still scans and publishes the 3H's empty page.
pub fn without_a_tag_the_reader_reports_none() {
    let mut s = crate::harness::image::slot_with(|options| options.filter_tag = false);
    s.establish();

    for _ in 0..400 {
        if s.log_contains("rfid: no tag (1)") {
            assert!(
                s.b.rfid.as_ref().unwrap().borrow().transceives > 0,
                "the reader did not scan"
            );
            s.property(14, 2, "\"0:0:0:0\"");
            return;
        }
        s.run(10);
    }
    panic!("reader did not report an empty field within 4 s of the link handshake");
}

/// Closing the contact after 500 ms open must prompt another protected read
/// of the same installed tag within 1 s.
pub fn closing_the_door_reads_the_tag_again() {
    let mut s = crate::harness::image::slot_with(|options| options.filter_tag = true);
    s.establish();
    for _ in 0..400 {
        if s.log_contains("rfid: tag") {
            break;
        }
        s.run(10);
    }
    let initial_reads =
        s.b.rfid
            .as_ref()
            .unwrap()
            .borrow()
            .tag
            .as_ref()
            .unwrap()
            .reads;
    assert!(initial_reads > 0, "the initial tag was not read");

    s.b.set_guard(true);
    s.run(500);
    let at_close =
        s.b.rfid
            .as_ref()
            .unwrap()
            .borrow()
            .tag
            .as_ref()
            .unwrap()
            .reads;
    s.b.set_guard(false);
    s.run(1000);
    let after_close =
        s.b.rfid
            .as_ref()
            .unwrap()
            .borrow()
            .tag
            .as_ref()
            .unwrap()
            .reads;
    assert!(
        after_close > at_close,
        "closing did not rescan the tag within 1 s"
    );
}

/// Startup reads the synthetic tag's data pages without changing its usage.
pub fn startup_reads_the_tag_without_writing_it() {
    let mut s = check_startup_read(filter_tag(
        [0x04, 0x31, 0x41, 0x59, 0x26, 0x53, 0x58],
        Password::Any,
    ));
    s.property(14, 1, "\"58:53:26:59:41:31:4\"");
    s.property(14, 2, "\"54:45:53:54\"");
}

/// Synthetic fixture from CortexSim 72932f29 tests/rfid.rs and the
/// reader driver's independent example. The first exchange must succeed.
pub fn startup_authenticates_the_fixed_example_on_the_first_try() {
    check_startup_read(filter_tag(
        [0x04, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66],
        Password::Fixed([0xEC, 0x98, 0x05, 0xC8]),
    ));
}

fn check_startup_read(mut tag: Ntag) -> Sim {
    let mut s = crate::harness::image::slot_with(|options| options.filter_tag = true);
    tag.set_word(8, 0);
    tag.pages[4] = *b"TEST";
    s.b.rfid.as_ref().unwrap().borrow_mut().tag = Some(tag);
    s.establish();

    for _ in 0..400 {
        if s.log_contains("rfid: tag") {
            break;
        }
        s.run(10);
    }

    {
        let reader = s.b.rfid.as_ref().unwrap().borrow();
        let tag = reader.tag.as_ref().unwrap();
        assert_eq!(tag.auths, 1, "expected one authentication at startup");
        assert_eq!(tag.failed_auths, 0, "authentication failed");
        assert_eq!(tag.reads, 2, "expected data and usage reads");
        assert!(tag.writes.is_empty(), "a read changed the tag");
        assert!(!reader.field_on(), "field left on after the read");
        assert_eq!(reader.nacked_starts, 0, "reader addressed while in reset");
    }
    s
}
