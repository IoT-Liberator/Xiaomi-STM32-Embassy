//! Exercise ordered MIIO batches and stale control requests on a running
//! controller. The property map is independent of the application.

use crate::harness::unit::{both, Contact, MiioLink, Unit};

fn generation(u: &mut Unit) -> u16 {
    u.get(91, 30)
        .trim_matches('"')
        .split(',')
        .nth(2)
        .unwrap()
        .parse()
        .unwrap()
}

pub fn invalid_favorite_in_a_batch_does_not_consume_the_following_setting() {
    let mut u = Unit::new(Default::default());
    let ids = u.ids();
    let (fs, fp) = ids.favorite;
    let (ss, sp) = ids.sound;
    let write = format!("down set_properties {fs} {fp} 4 {fs} {fp} 999 {ss} {sp} false");
    let expected = format!("result {fs} {fp} 0 {fs} {fp} -4005 {ss} {sp} 0");
    assert_eq!(u.ask(&write).trim(), expected);
    let read = format!("down get_properties {fs} {fp} 91 8 {ss} {sp}");
    let expected = format!("result {fs} {fp} 0 4 91 8 -4001 {ss} {sp} 0 false");
    assert_eq!(u.ask(&read).trim(), expected);
    assert_eq!(u.resets(), 0);
}

/// Delayed radio automation cannot undo an operator's later gesture.
pub fn a_local_mode_tap_invalidates_an_earlier_settings_request() {
    let mut u = Unit::new(Default::default());
    u.on();
    let (s, p) = u.ids().mode;
    u.change(s, p, "0");
    let old = generation(&mut u);
    u.press_and_release(u.panel().mode, 160);
    u.run(500);
    assert_eq!(u.get(s, p), "1");
    assert_eq!(generation(&mut u), old.wrapping_add(1));
    assert_eq!(u.set(91, 33, &format!("\"{old},0,0\"")), -4006);
    assert_eq!(u.get(s, p), "1");
    assert_eq!(u.get(2, 1), "true");
    assert!(u.clock() > 0);
}

/// Seed OFF before reset so every motor start is attributable to a command,
/// even when the board fixture normally restores a saved ON.
fn waiting_for_conditional_start() -> Unit {
    let mut u = Unit::silent(Default::default());
    let power = u.expected().power_bytes;
    both!(u, b => b.ee.borrow_mut().memory[power].fill(0));
    u.run(3500);
    u.establish();
    assert!(u.keeps(u.ids().power, "false"));
    u.change(91, 31, "\"0,6,100,0,5\"");
    u
}

pub fn a_conditional_start_consumes_its_generation_exactly_once() {
    let mut u = waiting_for_conditional_start();
    let (s, p) = u.ids().mode;
    let g = generation(&mut u);
    let request = |generation: u16, rev: u16| format!("\"0,{generation},0,{rev},1\"");
    assert_eq!(u.set(91, 32, &request(g, 5)), -4006, "wrong revision");
    assert_eq!(u.set(91, 32, &request(g.wrapping_sub(1), 6)), -4006);
    assert_eq!(both!(u, b => b.fan.borrow().run_episodes), 0);
    u.change(91, 32, &request(g, 6));
    let next = g.wrapping_add(1);
    assert_eq!(generation(&mut u), next);
    assert_eq!(u.set(91, 32, &request(g, 6)), -4006);
    assert_eq!(u.set(91, 32, &request(next, 6)), -4006, "already on");
    u.run(2000);
    assert_eq!(u.get(s, p), "0");
    assert!(u.clock() > 0);
    assert_eq!(generation(&mut u), next);
}

pub fn an_ordinary_mode_request_supersedes_a_pending_curve_switch() {
    let mut u = Unit::new(Default::default());
    u.on();
    let (s, p) = u.ids().mode;
    u.change(s, p, "0");
    u.change(91, 31, "\"1,8,100,0,1\"");
    let g = generation(&mut u);
    let request = |generation: u16| format!("\"1,{generation},1,8,0\"");
    u.change(s, p, "0"); // Even an unchanged operator request supersedes a decision.
    let next = g.wrapping_add(1);
    assert_eq!(generation(&mut u), next);
    assert_eq!(u.set(91, 32, &request(g)), -4006);
    assert_eq!(u.get(s, p), "0");
    u.change(91, 32, &request(next));
    assert_eq!(u.get(s, p), "1");
    assert_eq!(
        generation(&mut u),
        next,
        "a switch is not an operator action"
    );
}

pub fn out_of_range_favorites_never_reach_the_motor() {
    let mut u = Unit::running();
    let (s, p) = u.ids().favorite;
    let expected = u.clock();
    let too_high = (u.expected().top_favorite + 1).to_string();
    for bad in ["-1", &too_high, "65535", "true"] {
        assert_eq!(u.set(s, p, bad), -4005, "invalid Favorite level {bad}");
        u.run(600);
        assert_eq!(u.get(s, p), "9");
        assert_eq!(u.clock(), expected);
    }
    assert_eq!(u.resets(), 0);
}

/// A syntactically valid conditional command is still subject to the
/// contact interlock. Closing the cover must not replay the cancelled ON.
pub fn a_conditional_command_cannot_arm_a_start_through_an_open_contact() {
    let mut u = waiting_for_conditional_start();
    let (s, p) = u.ids().power;
    for &contact in Contact::fitted() {
        contact.set(&mut u, true);
        u.run(300);
        for field in [32, 33] {
            let g = generation(&mut u);
            let request = if field == 32 {
                format!("\"0,{g},0,6,1\"")
            } else {
                format!("\"{g},1,0\"")
            };
            let status = u.set(91, field, &request);
            assert_eq!(status, -4006, "91:{field}");
            assert_eq!(generation(&mut u), g, "refusal consumed a generation");
            u.run(800);
            assert_eq!(u.get(s, p), "false");
            assert_eq!(both!(u, b => b.fan.borrow().run_episodes), 0);
        }
        contact.set(&mut u, false);
        u.run(1500);
        assert_eq!(both!(u, b => b.fan.borrow().run_episodes), 0);
        assert_eq!(u.get(s, p), "false");
    }
    u.on();
    assert!(u.clock() > 0, "fresh command failed after contact closure");
}
