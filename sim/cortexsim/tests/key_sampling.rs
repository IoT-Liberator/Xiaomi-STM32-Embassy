//! The 3H's touch key (I2C3 0x10, IRQ on PC7) and rear button (PC12), as the log names the
//! presses (key 0 touch, key 1 button).

mod harness;
use harness::{
    image::{slot_with_clean_air, slot_with_host},
    profile::hz,
    sim::MiioLink,
};

// Touch key --------------------------------------------------------------

#[test]
fn a_short_touch_is_reported_once_as_key_0() {
    let mut s = slot_with_host();
    s.establish();
    s.touch(true);
    s.run(200);
    s.touch(false);
    let ev = s.observe_keys(400);
    assert_eq!(ev, vec![(0, false)], "press missing, repeated or not short");
}

#[test]
fn a_touch_held_two_seconds_is_a_long_press() {
    let mut s = slot_with_host();
    s.establish();
    s.touch(true);
    assert!(
        s.observe_keys(1500).is_empty(),
        "long press before two seconds"
    );
    assert_eq!(s.observe_keys(800), vec![(0, true)], "long press missing");
    s.touch(false);
    assert!(s.observe_keys(400).is_empty(), "press after long press");
}

#[test]
fn the_status_register_is_read_only_when_the_controller_signals() {
    let mut s = slot_with_host();
    s.establish();
    let before = s.b.dedicated_touch.as_ref().unwrap().borrow().status_reads;
    s.observe_keys(1000);
    assert_eq!(
        s.b.dedicated_touch.as_ref().unwrap().borrow().status_reads,
        before,
        "bus polled without a touch"
    );
}

// Rear button ------------------------------------------------------------

#[test]
fn a_short_press_is_reported_once() {
    let mut s = slot_with_host();
    s.establish();
    s.button(true);
    s.run(100);
    s.button(false);
    assert_eq!(
        s.observe_keys(300),
        vec![(1, false)],
        "press missing or repeated"
    );
}

#[test]
fn a_long_press_is_reported_while_held_and_not_again_on_release() {
    let mut s = slot_with_host();
    s.establish();
    s.button(true);
    assert_eq!(s.observe_keys(1800), vec![(1, true)], "long press missing");
    s.button(false);
    assert!(s.observe_keys(400).is_empty(), "press after long press");
}

#[test]
fn a_bounce_shorter_than_the_debounce_time_is_ignored() {
    let mut s = slot_with_host();
    s.establish();
    let mut all = vec![];
    for _ in 0..5 {
        s.button(true);
        s.run(12);
        s.button(false);
        all.extend(s.observe_keys(200));
    }
    assert!(all.is_empty(), "bounce reported");
}

/// Real contact bounce (toggles 1 ms apart) on a
/// press and a release around a 100 ms hold is one press.
#[test]
fn contact_bounce_on_press_and_release_is_one_press() {
    let mut s = slot_with_host();
    s.establish();
    let t = s.b.now_ps();
    {
        let mut b = s.b.keys[0].borrow_mut();
        b.bounce(t, 5, 1000, true);
        b.bounce(t + 100_000_000_000, 5, 1000, false);
    }
    assert_eq!(
        s.observe_keys(500),
        vec![(1, false)],
        "a bouncing press was not one press"
    );
}

#[test]
fn a_button_held_at_start_reports_nothing_for_that_press() {
    let mut s = slot_with_host();
    s.button(true);
    let initial = s.key_counts();
    s.establish();
    s.observe_keys(2500);
    s.button(false);
    s.observe_keys(400);
    assert_eq!(s.key_counts(), initial, "start-up press reported");
    s.button(true);
    s.run(100);
    s.button(false);
    assert_eq!(s.observe_keys(400), vec![(1, false)], "press missing");
}

#[test]
fn the_fan_is_not_affected_by_the_button() {
    let mut s = slot_with_clean_air();
    s.establish();
    // The first start is ~2 s after boot.
    s.wait_for_clock(hz::LOWEST, 4000).expect("fan changed");
    let before = s.clock();
    s.button(true);
    s.run(100);
    assert_eq!(s.clock(), before, "fan changed");
    s.button(false);
    s.observe_keys(400);
    assert_eq!(s.clock(), before, "fan changed");
    s.button(true);
    s.observe_keys(1800);
    assert_eq!(s.clock(), before, "fan changed");
    s.button(false);
    s.observe_keys(400);
    assert_eq!(s.clock(), before, "fan changed");
}

/// TIM2 is modelled after RM0402: CCR1 = 0 matches when the counter wraps,
/// so the timers go on after a compare value of 0: the firmware reprograms
/// the compare value and the press arrives.
#[test]
fn thread_mode_timers_survive_a_compare_value_of_zero() {
    let mut s = slot_with_host();
    s.establish();
    s.run(500);
    s.host_silent(true);
    let now = s.now_ms();
    s.wait_line("get_down", 1000, now).unwrap();
    s.run(30);
    s.b.pms.borrow_mut().enabled = false;
    s.write32(0x4000_0038, 0);
    s.button(true);
    s.run(150);
    let compare = s.read32(0x4000_0038);
    assert_ne!(compare, 0, "a compare value of 0 did not match");
    s.b.pms.borrow_mut().enabled = true;
    s.host_silent(false);
    s.run(100);
    s.button(false);
    assert_eq!(
        s.observe_keys(300),
        vec![(1, false)],
        "timers did not resume"
    );
}

// MB3 USART1 is the radio link. A larger divider slows the model's
// shifter while the other UART and peripherals keep their normal clocks.
const HOST_SR: u32 = 0x4001_1000;
const HOST_BRR: u32 = HOST_SR + 8;
const TXE: u32 = 1 << 7;
const BURST: &str = "down get_properties 2 1 2 2 3 6 3 7 3 8 4 1 4 3 6 1 91 1 91 2 91 3 91 5";

/// Exercise the independent contact cutoff while a slow MIIO reply consumes
/// the control task's transmit window and the key and particle receivers run.
#[test]
fn the_contact_cuts_the_motor_during_a_slow_host_reply() {
    let mut s = harness::image::running_slot();
    let divider = s.read32(HOST_BRR);
    let completed = s.host().results.len();
    let sent = s.host().sent.len();
    s.write32(HOST_BRR, 0xFFFF);
    s.host().queue.push_back(BURST.into());

    wait_for_slow_reply(&mut s, sent);
    assert!(s.clock() > 0, "motor was stopped before the contact opened");

    let keys = s.key_counts();
    s.button(true);
    {
        let now = s.b.now_ps();
        let mut particles = s.b.pms.borrow_mut();
        // Only this frame can carry the distinguishing measurement.
        particles.period_ms = 0;
        particles.pm25 = 74;
        let frame = particles.frame();
        particles.send(now, &frame);
    }
    s.b.set_guard(true);
    let at = s.now_us();
    while s.clock() > 0 && s.now_us().saturating_sub(at) < 20_000 {
        s.run(1);
    }
    let cutoff_us = s.now_us() - at;
    assert_eq!(s.clock(), 0, "the contact cutoff exceeded 20 ms");
    assert!(cutoff_us <= 20_000, "clock stop was observed too late");
    assert_eq!(
        s.host().results.len(),
        completed,
        "the host reply completed before the cutoff was observed"
    );
    s.run(80);
    s.button(false);
    let at = s.now_us();
    while s.key_counts() == keys && s.now_us().saturating_sub(at) < 200_000 {
        s.run(1);
    }
    let key_us = s.now_us() - at;
    assert!(key_us <= 200_000, "rear press was acknowledged too late");
    s.run(200);
    assert_eq!(
        harness::peripherals::key_events_between(keys, s.key_counts()),
        [(1, false)],
        "the short rear press was lost or repeated during host congestion"
    );
    assert_eq!(
        s.clock(),
        0,
        "traffic re-enabled drive with the contact open"
    );
    assert!(
        s.b.reset_log.is_empty(),
        "independent cutoff required a reset"
    );

    s.write32(HOST_BRR, divider);
    // Drain any truncated reply before asking for the newly processed sample.
    s.run(1000);
    assert_eq!(s.get(15, 5), "true", "the host missed the open contact");
    assert_eq!(s.get(3, 6), "47", "the H42 sample (raw 74) was lost");
    eprintln!("contact cutoff {cutoff_us} µs, rear release recognition {key_us} µs");
}

fn wait_for_slow_reply(s: &mut harness::sim::Sim, from: usize) {
    // Confirm the long query was sent and the transmitter has filled its data register.
    for _ in 0..2000 {
        if s.host()
            .sent
            .iter()
            .skip(from)
            .any(|(_, sent)| sent.trim_end() == BURST)
            && s.read32(HOST_SR) & TXE == 0
        {
            break;
        }
        s.run(1);
    }
    assert!(s
        .host()
        .sent
        .iter()
        .skip(from)
        .any(|(_, sent)| sent.trim_end() == BURST));
    assert_eq!(s.read32(HOST_SR) & TXE, 0, "MIIO TX was never occupied");
}

/// Check physical button recognition and the applied brightness after
/// each burst through the recovered radio link.
#[test]
fn short_rear_taps_keep_their_effects_across_slow_host_replies() {
    let mut s = harness::image::running_slot();
    s.change(6, 1, "0");
    s.run(100);
    assert_eq!(s.get(6, 1), "0", "initial brightness was not bright");
    let divider = s.read32(HOST_BRR);
    let keys = s.key_counts();
    for (wave, expected) in ["2", "1"].into_iter().enumerate() {
        let sent = s.host().sent.len();
        s.write32(HOST_BRR, 0xFFFF);
        s.host().queue.push_back(BURST.into());
        wait_for_slow_reply(&mut s, sent);
        for _ in 0..2 {
            s.button(true);
            s.run(80);
            s.button(false);
            s.run(80);
        }
        s.write32(HOST_BRR, divider);
        s.run(2300);
        assert_eq!(
            harness::peripherals::key_events_between(keys, s.key_counts()),
            vec![(1, false); 2 * (wave + 1)],
            "the slow UART displaced or duplicated a valid press"
        );
        assert_eq!(s.get(6, 1), expected, "brightness effects were lost");
    }
    assert!(s.clock() > 0, "rear taps affected motor drive");
    assert!(s.b.reset_log.is_empty());
}
