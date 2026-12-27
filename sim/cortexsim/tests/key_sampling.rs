//! The 3H's touch key (I2C3 0x10, IRQ on PC7) and rear button (PC12), as the log names the
//! presses (key 0 touch, key 1 button).

mod harness;
use harness::{
    image::{slot_with_clean_air, slot_with_host},
    profile::hz,
    sim::MiioLink,
};

// Touch key --------------------------------------------------------------

/// Hold the other two vectors pending at the NVIC while the PC7 vector runs.
/// A shared EXTI pending register must not make the touch handler own all bits.
#[test]
fn the_touch_interrupt_leaves_pending_motor_and_door_edges_armed() {
    const EXTI_IMR: u32 = 0x4001_3c00;
    const EXTI_PR: u32 = EXTI_IMR + 0x14;
    const MOTOR_LINES: u32 = 1 | (1 << 4);
    const MOTOR_IRQS: u32 = (1 << 6) | (1 << 10);
    let mut s = slot_with_clean_air();
    s.establish();
    s.wait_for_clock(hz::LOWEST, 4000).unwrap();
    s.run(1000); // Let the simulated fan reach speed before masking the tach interrupt.
    s.write32(0xe000_e180, MOTOR_IRQS);
    s.run(25);
    s.b.set_door(true);
    s.run(1);
    assert_eq!(s.read32(EXTI_PR) & MOTOR_LINES, MOTOR_LINES);
    let reads = s.b.touch.borrow().status_reads;
    s.touch(true);
    s.run(25);
    assert!(
        s.b.touch.borrow().status_reads > reads,
        "PC7 was not serviced"
    );
    assert_eq!(
        s.read32(EXTI_IMR) & MOTOR_LINES,
        MOTOR_LINES,
        "PC7 masked motor lines"
    );
    assert_eq!(
        s.read32(EXTI_PR) & MOTOR_LINES,
        MOTOR_LINES,
        "PC7 consumed motor edges"
    );
    s.write32(0xe000_e100, MOTOR_IRQS);
    s.run(5);
    assert_eq!(
        s.read32(EXTI_PR) & MOTOR_LINES,
        0,
        "pending interrupt not serviced"
    );
}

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
    let before = s.b.touch.borrow().status_reads;
    s.observe_keys(1000);
    assert_eq!(
        s.b.touch.borrow().status_reads,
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
        let mut b = s.b.button.borrow_mut();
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
