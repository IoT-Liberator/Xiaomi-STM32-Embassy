//! The boards whose loader finds a mark in the flash when it has to stay: 4, 4 Pro and Smartmi.
//! The firmware leaves the mark and gives way with a reset. The 3H leaves a flag instead
//! (`slot_flag.rs`), and the Elite takes a file itself (`receiver.rs`).

use crate::harness::run_ends::End;
use crate::harness::unit::{both, MiioLink, Slot, Transfer, Unit};
use cortexsim_core::cpu::Memory;

/// The page with the loader's mark and the first word of the application.
fn mark(id: &str) -> (u32, u32) {
    match id {
        "mb5" | "vb4" => (0x0800_7800, 0x0800_8000),
        "za1" => (0x0807_F800, 0x0800_2000),
        _ => panic!("{id} has no such mark"),
    }
}

/// What the original firmware of 4, 4 Pro and Smartmi does at an update offer: the fan
/// stops, one page is erased, the mark is written, and a reset gives way to the loader.
pub fn the_unit_gives_way_to_its_loader_on_request_or_after_failed_starts() {
    for how in ["request", "request with a word", "failed starts"] {
        let request = how.starts_with("request");
        let mut u = Unit::with_host(20);
        let (page, vectors) = mark(u.id);
        let id = u.id;
        let b = u.transfer();
        for at in (page - 4..page + 0x800).step_by(4) {
            b.mcu.load(&(0xA500_0000 | at).to_le_bytes(), at);
        }
        let first = b.mcu.mem.read32(vectors);
        let flash = firmware_scenarios::FlashSnapshot::capture(&b.mcu);
        let mut writes = None;
        let word = |u: &Unit, at: u32| match &u.board {
            Transfer(s) => s.word(at),
            Slot(_) => 0,
        };
        let expected = match how {
            _ if request => {
                u.run(8000);
                let (s, p, v) = u.favorite_run()[0];
                u.change(s, p, v);
                u.run(2000);
                assert!(u.clock() > 0);
                writes = Some(u.transfer().ee.borrow().data_writes);
                both!(u, b => b.host.queue.push_back(if how == "request" { "down update_fw" } else { "down update_fw auto" }.into()));
                1
            }
            "failed starts" => {
                for _ in 0..3 {
                    u.run(1500);
                    u.end(End::Fault);
                    u.run(10);
                }
                4
            }
            _ => unreachable!("unknown handover scenario"),
        };
        for _ in 0..if request { 250 } else { 500 } {
            if word(&u, page) == 0xFFFF_FF01 && u.resets() == expected {
                break;
            }
            u.run(10);
        }
        assert_eq!(
            (word(&u, page), u.resets()),
            (0xFFFF_FF01, expected),
            "{id}, {how}: the mark"
        );
        assert!(
            (1..0x200).all(|i| word(&u, page + 4 * i) == u32::MAX),
            "{id}: one page erased"
        );
        assert_eq!(
            (word(&u, page - 4), word(&u, vectors)),
            (0xA500_0000 | (page - 4), first),
            "{id}: nothing else"
        );
        flash.check(&u.transfer().mcu, &[page..page + 0x800]);
        if let Some(before) = writes {
            let b = u.transfer();
            assert_eq!(
                b.ee.borrow().data_writes,
                before,
                "EEPROM writes during update"
            );
            assert_eq!(b.reset_log[0].1, "SYSRESETREQ");
            assert!(
                b.fan.borrow().last_stop_us + 40_000 < b.reset_log[0].0 / 1000,
                "the fan stops first"
            );
        }
        if how == "failed starts" {
            u.run(500);
            assert_eq!(u.failed_starts(), Some(1), "{id}: three new attempts");
        }
    }
}

/// Silence does not request the loader or write the update page.
pub fn radio_silence_never_marks_a_page_for_the_loader() {
    let mut unit = Unit::with_host(0);
    let (page, _) = mark(unit.id);
    let board = unit.transfer();
    let before = board.mcu.mem.read32(page);
    let flash = firmware_scenarios::FlashSnapshot::capture(&board.mcu);

    unit.run(61_000);

    assert_eq!(unit.resets(), 0);
    assert_eq!(unit.failed_starts(), Some(0));
    let board = unit.transfer();
    assert_eq!(board.mcu.mem.read32(page), before);
    flash.check(&board.mcu, &[]);
}
