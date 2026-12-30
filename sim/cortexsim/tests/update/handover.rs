//! The boards that give way to their loader for an update: all but the Elite, which takes the
//! file itself. A stop on the way there is no stop of the application (`../restart.rs`).

use crate::harness::unit::{both, MiioLink, Slot, Transfer, Unit};

/// Both loader paths mask interrupts and record HAND_OVER before erasing
/// flash. Measuring the later reset would include the erase time.
fn handing_over(u: &Unit) -> bool {
    let reason = match &u.board {
        Slot(s) => s.read32(0x2003_FFF8) >> 12 & 7,
        Transfer(s) => s.reg(0x4000_6C20),
    };
    reason == 5
}

/// Stop the drive with one get_down reply from the simulated radio.
/// No further reply can wake the control task. The rotor may still turn.
fn request_update() -> Unit {
    let mut u = Unit::running();
    let fan = both!(u, b => b.fan.clone());
    let before = fan.borrow().fg_pulses;
    u.run(100);
    assert!(fan.borrow().fg_pulses > before, "no feedback before update");
    assert!(!handing_over(&u));
    u.host().queue.push_back("down update_fw".into());
    for _ in 0..1000 {
        u.run(1);
        if u.clock() == 0 {
            break;
        }
    }
    assert_eq!(u.clock(), 0, "update did not stop the drive");
    assert_eq!(u.host().sent.last().unwrap().1, "down update_fw");
    u.host().silent = true;
    u
}

fn wait_for_handover(u: &mut Unit) {
    let sent = u.host().sent.len();
    for _ in 0..1100 {
        if handing_over(u) {
            break;
        }
        u.run(1);
    }
    assert!(handing_over(u), "no hand-over after the update");
    assert_eq!(both!(u, b => b.mcu.cpu.regs.primask), 1);
    assert_eq!(u.resets(), 0);
    assert_eq!(u.clock(), 0);
    assert_eq!(u.host().sent.len(), sent);
}

pub fn quiet_feedback_allows_handover_without_the_host() {
    let mut u = request_update();
    both!(u, b => b.fan.borrow_mut().set_stalled(b.now_ps(), true));
    let fan = both!(u, b => b.fan.clone());
    let pulses = fan.borrow().fg_pulses;
    wait_for_handover(&mut u);
    assert_eq!(fan.borrow().fg_pulses, pulses);
    let elapsed = u.now_ms() - fan.borrow().last_stop_us / 1000;
    // The supervisor samples every 5 ms. The slot path also drains the UART
    // and samples again after 5 ms. Observe both paths in whole milliseconds.
    eprintln!(
        "{}: quiet rotor, hand-over {elapsed} ms after drive stop",
        u.id
    );
    assert!(
        elapsed >= 499,
        "hand-over before standstill at {elapsed} ms"
    );
    assert!(
        elapsed <= 525,
        "standstill ignored until the host timeout at {elapsed} ms"
    );
}

pub fn continuing_feedback_delays_handover_until_the_deadline() {
    let mut u = request_update();
    let requested = u.host().sent.last().unwrap().0;
    let fan = both!(u, b => b.fan.clone());
    // Confirm that the simulated rotor still supplies pulses in the last
    // 100 ms. The one-second limit starts at the request, before drive stop.
    while u.now_ms() < requested + 900 && !handing_over(&u) {
        u.run(1);
    }
    let pulses = fan.borrow().fg_pulses;
    wait_for_handover(&mut u);
    let elapsed = u.now_ms() - requested;
    eprintln!(
        "{}: coasting rotor, hand-over {elapsed} ms after request",
        u.id
    );
    assert!(
        elapsed >= 1000,
        "hand-over with a spinning rotor at {elapsed} ms"
    );
    assert!(
        elapsed <= 1025,
        "missed the update deadline at {elapsed} ms"
    );
    assert!(fan.borrow().fg_pulses > pulses, "missing coast-down pulses");
}

/// The hand-over to the loader hangs, after two stops that counted: it is not the third.
pub fn a_stop_during_the_hand_over_does_not_count() {
    let mut u = Unit::running();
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
        if handing_over(&u) {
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
