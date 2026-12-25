//! The boards that give way to their loader for an update: all but the Elite, which takes the
//! file itself. A stop on the way there is no stop of the application (`restart.rs`).

mod harness;

use harness::any_board::{MiioLink, Other, ThreeH, Unit, both};

/// The hand-over to the loader hangs, after two stops that counted: it is not the third.
#[test]
fn a_stop_during_the_hand_over_does_not_count() {
    let mut u = Unit::running();
    // Where the reason is noted: a backup register, or the 3H's reserved RAM.
    let noted = |u: &mut Unit| match &u.board {
        ThreeH(s) => s.read32(0x2003_FFF8) >> 12 & 7,
        Other(s) => s.reg(0x4000_6C20),
    };
    for n in 1..=2 {
        u.hang();
        u.run(16_000);
        assert_eq!(u.resets(), n);
    }
    both!(u, b => b.host.queue.push_back("down update_fw".into()));
    let mut under_way = false;
    for _ in 0..400_000 {
        both!(u, b => {
            let next = b.mcu.ns() + 20_000;
            b.run_until_ns(next);
        });
        if noted(&mut u) == 5 {
            under_way = true;
            break;
        }
    }
    assert!(under_way, "{}: no hand-over", u.id);
    assert_eq!(u.clock(), 0, "the fan stops first");
    let at = u.endless_loop();
    both!(u, b => b.mcu.cpu.regs.r[15] = at);
    u.run(16_000);
    assert_eq!(u.resets(), 3);
    assert!(u.clock() > 0, "{}: the hand-over counted", u.id);
}
