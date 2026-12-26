//! The filter's tag and its reader: the limit of the speed without a tag, the use that is
//! written to it, what it says about the filter, and a tag or a reader that does not answer.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use cortexsim_core::f4::I2cDevice;
use cortexsim_core::system::System;
use cortexsim_purifier::devices::{Clrc663, Password};

use crate::harness::{image::{transfer_with, transfer_with_tag}, sim::{MiioLink, TransferSim}};

/// The reader is optional, and the top Favorite level needs a tag.
pub fn needs_a_tag_for_the_top_favorite() {
    let id = crate::harness::image::board_id();
    for (reader, tag, rpm) in [(false, false, Some("600")), (true, true, None)] {
        let mut s = transfer_with(id, |o| (o.reader, o.filter_tag) = (reader, tag));
        s.establish();
        s.set(2, 1, "true");
        s.run(1000);
        s.set(9, 5, "11");
        s.set(2, 4, "2");
        s.run(700);
        let v = s.get(9, 4);
        match rpm {
            Some(r) => assert_eq!(v, r, "no reader"),
            None => assert!(v.parse::<u32>().unwrap() > 600, "with a tag: {v}"),
        }
    }
}

pub fn needs_a_readable_tag_above_600() {
    let id = crate::harness::image::board_id();
    // A tag, none, and one that refuses the password.
    for (tag, wrong) in [(true, false), (false, false), (true, true)] {
        let mut s = transfer_with_tag(id, |o| o.filter_tag = tag);
        if wrong {
            s.b.rfid.as_ref().unwrap().borrow_mut().tag.as_mut().unwrap().password = Password::Fixed([1, 2, 3, 4]);
        }
        let fits = tag && !wrong;
        s.establish();
        s.set(2, 1, "true");
        s.run(6000);
        s.property(2, 2, if fits { "0" } else { "4" });
        // Particles at 86: band 3.
        for mode in ["0", "2"] {
            s.set(9, 5, "11");
            s.set(2, 4, mode);
            s.run(3000);
            let v: u32 = s.get(9, 4).parse().unwrap();
            assert_eq!(v > 600, fits, "{id} mode {mode}: {v}");
            assert!(v >= 600);
        }
        s.property(4, 1, if fits { "100" } else { "-4004" });
        s.property(4, 4, if fits { "291" } else { "-4004" });
    }
}

/// The tag's UID and description, as read and as reported.
pub fn describes_its_filter() {
    let id = crate::harness::image::board_id();
    let mut s = transfer_with_tag(id, |_| {});
    let pages = [[0xA1, 0x02, 0x0C, 0xFF], *b"0011", [0x17, 0x0B, 0x05, 0x00], [0, 1, 0xFE, 0x20]];
    s.b.rfid.as_ref().unwrap().borrow_mut().tag.as_mut().unwrap().pages[4..8].copy_from_slice(&pages);
    s.establish();
    s.run(2000);
    let uid = s.b.rfid.as_ref().unwrap().borrow().tag.as_ref().unwrap().uid();
    let hex = |b: &mut dyn Iterator<Item = u8>| b.map(|b| format!("{b:x}")).collect::<Vec<_>>().join(":");
    let uid = hex(&mut uid.into_iter().rev());
    // 4 Pro reads page 5 as a number, 4 gives its bytes.
    let product = if id == "vb4" { "11" } else { "30:30:31:31" };
    for (piid, value) in [(1, uid.as_str()), (2, "a1:2:c:ff"), (3, product), (4, "17:b:5:0"), (5, "0:1:fe:20")] {
        s.property(12, piid, &format!("\"{value}\""));
    }
    assert!(s.ask("down set_properties 12 3 5").ends_with("12 3 -4003"));
    let sent = s.b.host.lines_since("properties_changed", 0).join(" ");
    assert!(sent.contains(&format!(" 12 1 \"{uid}\"")), "{sent}");
    assert_eq!(sent.contains(" 12 3 "), id == "vb4", "{sent}");
    for quiet in [" 12 2 ", " 12 4 ", " 12 5 "] {
        assert!(!sent.contains(quiet), "{quiet} in {sent}");
    }
    // Other filters, then none. Each byte is a decimal place, 0 if no digit.
    for (page, number, bytes) in [
        (*b"0050", "50", "30:30:35:30"),
        (*b"\0\x0073", "73", "0:0:37:33"),
        (*b"73\0\0", "7300", "37:33:0:0"),
        ([1, 2, 3, 4], "0", "1:2:3:4"),
    ] {
        s.b.set_guard(true);
        s.run(500);
        s.b.rfid.as_ref().unwrap().borrow_mut().tag.as_mut().unwrap().pages[5] = page;
        s.b.set_guard(false);
        s.run(3000);
        let value = if id == "vb4" { number } else { bytes };
        s.property(12, 3, &format!("\"{value}\""));
    }
    s.b.set_guard(true);
    s.run(500);
    s.b.rfid.as_ref().unwrap().borrow_mut().tag = None;
    s.b.set_guard(false);
    s.run(3000);
    s.property(12, 1, "\"0:0:0:0:0:0:0\"");
    s.property(12, 2, "\"0:0:0:0\"");
    s.property(12, 3, if id == "vb4" { "\"0\"" } else { "\"0:0:0:0\"" });
}

pub fn counts_the_filter_on_its_tag() {
    let id = crate::harness::image::board_id();
    let mut s = transfer_with_tag(id, |_| {});
    let reader = s.b.rfid.clone().unwrap();
    reader.borrow_mut().tag.as_mut().unwrap().set_word(8, 7200);
    let used = || reader.borrow().tag.as_ref().unwrap().word(8);
    s.establish();
    s.set(2, 1, "true");
    s.run(3000);
    s.property(4, 3, "2");
    s.run(290_000);
    assert_eq!(used(), 7200, "written too early");
    s.run(15_000);
    // 1.5 a second in this air, but the first seconds without a reading.
    let now = used();
    assert!((7640..=7651).contains(&now), "{now}");
    let r = reader.borrow();
    let writes = &r.tag.as_ref().unwrap().writes;
    assert_eq!(writes.iter().map(|w| w.0).collect::<Vec<_>>(), [8], "one page, once");
    assert!(!r.field_on());
    drop(r);
    // Another filter counts from what its tag says.
    s.b.set_guard(true);
    s.run(200);
    reader.borrow_mut().tag.as_mut().unwrap().set_word(8, 3600 * 700);
    s.b.set_guard(false);
    s.run(1500);
    s.property(4, 1, "90");
    s.property(4, 3, "700");
}

/// Out of reach without an opened door, past the time of a write.
pub fn leaves_a_silent_tag_alone() {
    let id = crate::harness::image::board_id();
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
    fn start(&mut self, sys: &System, read: bool) -> bool {
        if self.hangs.get() {
            self.refused.set(self.refused.get() + 1);
            return false;
        }
        self.reader.borrow_mut().start(sys, read)
    }
    fn write(&mut self, sys: &System, byte: u8) -> bool {
        self.reader.borrow_mut().write(sys, byte)
    }
    fn read(&mut self, sys: &System) -> u8 {
        self.reader.borrow_mut().read(sys)
    }
    fn stop(&mut self, sys: &System) {
        self.reader.borrow_mut().stop(sys);
    }
}

pub fn resets_a_hanging_reader() {
    let id = crate::harness::image::board_id();
    // A hang that a reset ends, one that it does not, and one with a door.
    for (cured, door) in [(true, false), (false, false), (true, true)] {
        let mut s = transfer_with_tag(id, |_| {});
        let reader = s.b.rfid.clone().unwrap();
        let (hangs, refused) = (Rc::new(Cell::new(false)), Rc::new(Cell::new(0)));
        let reset = s.b.product.reader_reset;
        for bus in s.b.mcu.sys.p.f4.i2c_devs.borrow_mut().iter_mut() {
            for d in bus.iter_mut().filter(|d| d.0 == 0x28) {
                d.1 = Rc::new(RefCell::new(Hanging { reader: reader.clone(), hangs: hangs.clone(), refused: refused.clone() }));
            }
        }
        let used = || reader.borrow().tag.as_ref().unwrap().word(8);
        // Fine steps: the reset pulse takes 10 ms.
        let watch = |s: &mut TransferSim, ms: u64| {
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
            s.property(4, 1, "100");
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
        s.property(4, 1, "100");
        let before = refused.get();
        s.run(20_000);
        assert!(refused.get() <= before, "no search: {} starts refused", refused.get() - before);
        assert!(!reader.borrow().field_on());
    }
}
