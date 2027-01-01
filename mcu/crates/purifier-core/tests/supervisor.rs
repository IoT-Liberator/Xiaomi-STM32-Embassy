//! The rules of the motor supervisor. `docs/apps/purifier/motor-supervision.md` lists them with the tests here.
use purifier_core::*;
use purifier_core::{
    motor::{RpmLimits, Safety},
    profile::Rpm,
};

type Supervisor = purifier_core::RpmSupervisor;
type Drive = purifier_core::Drive<Rpm>;
type Output = purifier_core::Output<Rpm>;

fn limits() -> RpmLimits {
    RpmLimits {
        minimum: Rpm::new(100).unwrap(),
        maximum: Rpm::new(2000).unwrap(),
        stall_threshold: Rpm::new(500).unwrap(),
        spinup_grace_ms: 100,
        stall_window_ms: 200,
        retry_backoff_ms: 500,
        max_retries: 2,
        healthy_reset_ms: 400,
        min_change_interval_ms: 500,
    }
}
fn step(s: &mut Supervisor, t: u64, door: Door, pulses: u32) -> Output {
    s.step(
        Instant::from_millis(t),
        Inputs {
            door,
            tach_pulses: pulses,
        },
    )
}
fn run(rpm: u16) -> Drive {
    Drive::Run(Rpm::new(rpm).unwrap())
}

#[test]
fn rpm_limits_use_the_shared_timing_policy() {
    let rpm = RpmLimits::for_range(Rpm::new(390).unwrap(), Rpm::new(2150).unwrap());
    assert_eq!(
        (
            rpm.minimum.get(),
            rpm.stall_threshold.get(),
            rpm.maximum.get()
        ),
        (390, 390, 2150)
    );
    assert_eq!(rpm.spinup_grace_ms, 5_000);
    assert_eq!(rpm.stall_window_ms, 2_000);
    assert_eq!(rpm.retry_backoff_ms, 10_000);
    assert_eq!(rpm.max_retries, 2);
    assert_eq!(rpm.healthy_reset_ms, 30_000);
    assert_eq!(rpm.min_change_interval_ms, 500);
}

#[test]
fn without_parameters_the_motor_never_runs() {
    let mut s = Supervisor::new(None).unwrap();
    s.request_speed(Rpm::new(1000));
    let o = step(&mut s, 0, Door::Unknown, 0);
    assert_eq!(o.drive, Drive::Stop);
    assert!(
        o.inhibit
            .contains(Inhibit::PARAMS_UNKNOWN.union(Inhibit::DOOR))
    );
    assert_eq!(step(&mut s, 1000, Door::Closed, 0).drive, Drive::Stop);
}
#[test]
fn a_door_that_is_not_known_closed_stops_the_motor_at_once() {
    let mut s = Supervisor::new(Some(limits())).unwrap();
    s.request_speed(Rpm::new(1000));
    assert_eq!(step(&mut s, 0, Door::Open, 0).drive, Drive::Stop);
    assert_eq!(step(&mut s, 1, Door::Closed, 0).drive, run(1000));
    let o = step(&mut s, 2, Door::Unknown, 0);
    assert_eq!(o.drive, Drive::Stop);
    assert!(o.inhibit.contains(Inhibit::DOOR));
}
#[test]
fn a_stop_is_immediate_and_starts_the_interval_before_the_next_run() {
    let mut s = Supervisor::new(Some(limits())).unwrap();
    s.request_speed(Rpm::new(100));
    step(&mut s, 0, Door::Closed, 0);
    s.request_speed(Rpm::new(0));
    assert_eq!(step(&mut s, 1, Door::Closed, 0).drive, Drive::Stop);
    s.request_speed(Rpm::new(200));
    assert_eq!(step(&mut s, 500, Door::Closed, 0).drive, Drive::Stop);
    assert_eq!(step(&mut s, 501, Door::Closed, 0).drive, run(200));
}
#[test]
fn the_latest_request_is_clamped_and_waits_for_the_interval() {
    let mut s = Supervisor::new(Some(limits())).unwrap();
    s.request_speed(Rpm::new(1));
    assert_eq!(step(&mut s, 0, Door::Closed, 0).drive, run(100));
    s.request_speed(Rpm::new(200));
    assert_eq!(step(&mut s, 499, Door::Closed, 0).drive, run(100));
    s.request_speed(Rpm::new(u16::MAX));
    assert_eq!(step(&mut s, 500, Door::Closed, 0).drive, run(2000));
}
#[test]
fn the_retry_delay_runs_on_while_the_door_is_open() {
    let mut s = Supervisor::new(Some(limits())).unwrap();
    s.request_speed(Rpm::new(1000));
    step(&mut s, 0, Door::Closed, 0);
    step(&mut s, 150, Door::Closed, 0);
    assert_eq!(
        step(&mut s, 300, Door::Closed, 0).stall,
        StallState::Backoff { attempt: 1 }
    );
    assert_eq!(step(&mut s, 400, Door::Open, 0).drive, Drive::Stop);
    assert_eq!(step(&mut s, 799, Door::Closed, 0).drive, Drive::Stop);
    assert_eq!(step(&mut s, 800, Door::Open, 0).drive, Drive::Stop);
    assert_eq!(step(&mut s, 801, Door::Closed, 0).drive, run(1000));
}
#[test]
fn a_stall_is_found_at_the_exact_limit_and_retried_a_limited_number_of_times() {
    let mut s = Supervisor::new(Some(limits())).unwrap();
    s.request_speed(Rpm::new(1000));
    step(&mut s, 0, Door::Closed, 0);
    assert_eq!(step(&mut s, 150, Door::Closed, 0).drive, run(1000));
    assert_eq!(step(&mut s, 299, Door::Closed, 1).drive, run(1000));
    assert_eq!(step(&mut s, 498, Door::Closed, 0).drive, run(1000));
    assert_eq!(
        step(&mut s, 499, Door::Closed, 0).stall,
        StallState::Backoff { attempt: 1 }
    );
    assert_eq!(step(&mut s, 999, Door::Closed, 0).drive, run(1000));
    assert_eq!(step(&mut s, 1149, Door::Closed, 0).drive, run(1000));
    assert_eq!(step(&mut s, 1298, Door::Closed, 0).drive, run(1000));
    assert_eq!(
        step(&mut s, 1299, Door::Closed, 0).stall,
        StallState::Backoff { attempt: 2 }
    );
    assert_eq!(step(&mut s, 1799, Door::Closed, 0).drive, run(1000));
    assert_eq!(step(&mut s, 1949, Door::Closed, 0).drive, run(1000));
    assert_eq!(
        step(&mut s, 2099, Door::Closed, 0).stall,
        StallState::Latched
    );
    for t in 2100..5000 {
        assert_eq!(step(&mut s, t, Door::Closed, 0).drive, Drive::Stop);
    }
    s.request_speed(Rpm::new(0));
    step(&mut s, 5000, Door::Open, 0);
    s.request_speed(Rpm::new(1000));
    assert_eq!(
        step(&mut s, 6000, Door::Closed, 0).stall,
        StallState::Latched
    );
    assert!(s.clear_fault());
    assert_eq!(step(&mut s, 7000, Door::Open, 0).drive, Drive::Stop);
}
#[test]
fn stalls_are_counted_across_stops_until_a_healthy_run() {
    let mut s = Supervisor::new(Some(limits())).unwrap();
    s.request_speed(Rpm::new(1000));
    step(&mut s, 0, Door::Closed, 0);
    step(&mut s, 300, Door::Closed, 0);
    assert_eq!(s.stall_attempts(), 1);
    s.request_speed(Rpm::new(0));
    step(&mut s, 800, Door::Closed, 0);
    assert_eq!(s.stall_attempts(), 1);
    s.request_speed(Rpm::new(1000));
    step(&mut s, 801, Door::Closed, 0);
    step(&mut s, 901, Door::Closed, 1);
    step(&mut s, 1000, Door::Closed, 1);
    step(&mut s, 1100, Door::Closed, 1);
    step(&mut s, 1200, Door::Closed, 1);
    step(&mut s, 1301, Door::Closed, 1);
    assert_eq!(s.stall_attempts(), 0);
}
#[test]
fn time_saturates_and_a_jump_back_stops_a_running_motor() {
    assert_eq!(
        Instant::from_millis(1).millis_since(Instant::from_millis(2)),
        0
    );
    let mut s = Supervisor::new(Some(limits())).unwrap();
    s.request_speed(Rpm::new(100));
    step(&mut s, u64::MAX, Door::Closed, 0);
    s.request_speed(Rpm::new(200));
    assert_eq!(step(&mut s, u64::MAX, Door::Closed, 0).drive, run(100));
    assert_eq!(step(&mut s, 0, Door::Closed, 0).drive, Drive::Stop);
}
#[test]
fn below_the_threshold_no_stall_is_detected() {
    let mut s = Supervisor::new(Some(limits())).unwrap();
    s.request_speed(Rpm::new(499));
    step(&mut s, 0, Door::Closed, 0);
    assert_eq!(step(&mut s, 100_000, Door::Closed, 0).drive, run(499));
}
#[test]
fn parameters_that_break_a_rule_are_refused() {
    let mut r = limits();
    assert!(Rpm::new(0).is_none());
    r.minimum = Rpm::new(501).unwrap();
    assert_eq!(Supervisor::new(Some(r)).err(), Some(ParamsError::Frequency));
    r = limits();
    r.stall_threshold = Rpm::new(r.maximum.get() + 1).unwrap();
    assert_eq!(Supervisor::new(Some(r)).err(), Some(ParamsError::Frequency));
    r = limits();
    r.stall_window_ms = 0;
    assert_eq!(
        Supervisor::new(Some(r)).err(),
        Some(ParamsError::StallWindow)
    );
    r = limits();
    r.min_change_interval_ms = 499;
    assert_eq!(
        Supervisor::new(Some(r)).err(),
        Some(ParamsError::ChangeInterval)
    );
    r = limits();
    r.retry_backoff_ms = 499;
    assert_eq!(Supervisor::new(Some(r)).err(), Some(ParamsError::Backoff));
    r = limits();
    r.healthy_reset_ms = 199;
    assert_eq!(
        Supervisor::new(Some(r)).err(),
        Some(ParamsError::HealthyReset)
    );
    r = limits();
    r.max_retries = 11;
    assert_eq!(
        Supervisor::new(Some(r)).err(),
        Some(ParamsError::MaxRetries)
    );
}

#[test]
fn a_speed_change_does_not_restart_the_grace_and_without_retries_a_stall_latches() {
    let mut r = limits();
    r.max_retries = 0;
    r.spinup_grace_ms = 600;
    let mut s = Supervisor::new(Some(r)).unwrap();
    s.request_speed(Rpm::new(1000));
    step(&mut s, 0, Door::Closed, 0);
    s.request_speed(Rpm::new(1200));
    for t in [100, 200, 300, 400] {
        assert_eq!(step(&mut s, t, Door::Closed, 0).drive, run(1000));
    }
    assert_eq!(step(&mut s, 500, Door::Closed, 0).drive, run(1200));
    assert_eq!(step(&mut s, 650, Door::Closed, 0).drive, run(1200));
    assert_eq!(step(&mut s, 799, Door::Closed, 0).drive, run(1200));
    let o = step(&mut s, 800, Door::Closed, 0);
    assert_eq!(o.stall, StallState::Latched);
    assert!(o.inhibit.contains(Inhibit::LATCHED));
}

#[test]
fn clearing_does_nothing_unless_the_fault_is_latched() {
    fn run_to_latch(poll: bool) -> (u64, u8) {
        let mut s = Supervisor::new(Some(limits())).unwrap();
        let mut now = 0;
        loop {
            s.request_speed(Rpm::new(1000));
            if poll {
                assert!(!s.clear_fault());
            }
            let o = step(&mut s, now, Door::Closed, 0);
            if o.stall == StallState::Latched {
                let attempts = s.stall_attempts();
                assert!(s.clear_fault());
                assert_eq!(s.stall_attempts(), 0);
                assert_eq!(s.output(), o);
                return (now, attempts);
            }
            now += 50;
            assert!(now < 5000);
        }
    }
    fn toggled(poll: bool) -> (u64, u8) {
        let mut r = limits();
        r.max_retries = 1;
        let mut s = Supervisor::new(Some(r)).unwrap();
        for cycle in 0..6 {
            let start = cycle * 600;
            s.request_speed(Rpm::new(1000));
            if poll {
                assert!(!s.clear_fault());
            }
            assert_eq!(step(&mut s, start, Door::Closed, 0).drive, run(1000));
            s.request_speed(Rpm::new(0));
            if poll {
                assert!(!s.clear_fault());
            }
            let out = step(&mut s, start + 100, Door::Closed, 0);
            if out.stall == StallState::Latched {
                return (start + 100, s.stall_attempts());
            }
        }
        panic!("locked rotor never latched");
    }
    assert_eq!(run_to_latch(true), run_to_latch(false));
    assert_eq!(toggled(true), toggled(false));
    assert_eq!(toggled(true), (3100, 2));
}

#[test]
fn switching_off_and_on_cannot_hide_a_locked_rotor() {
    let mut r = limits();
    r.max_retries = 1;
    let mut s = Supervisor::new(Some(r)).unwrap();
    for cycle in 0..6 {
        let start = cycle * 600;
        s.request_speed(Rpm::new(1000));
        assert_eq!(step(&mut s, start, Door::Closed, 0).drive, run(1000));
        s.request_speed(Rpm::new(0));
        let o = step(&mut s, start + 100, Door::Closed, 0);
        if cycle == 2 {
            assert_eq!(o.stall, StallState::Backoff { attempt: 1 });
        }
        if cycle == 5 {
            assert_eq!(o.stall, StallState::Latched);
        }
        assert_eq!(o.drive, Drive::Stop);
    }
    s.request_speed(Rpm::new(1000));
    assert_eq!(
        step(&mut s, 5000, Door::Closed, 0).stall,
        StallState::Latched
    );
}

#[test]
fn opening_the_door_cannot_hide_a_locked_rotor() {
    let mut r = limits();
    r.max_retries = 0;
    let mut s = Supervisor::new(Some(r)).unwrap();
    s.request_speed(Rpm::new(1000));
    for cycle in 0..3 {
        let start = cycle * 600;
        assert_eq!(step(&mut s, start, Door::Closed, 0).drive, run(1000));
        let o = step(&mut s, start + 100, Door::Open, 0);
        assert_eq!(o.drive, Drive::Stop);
        if cycle == 2 {
            assert_eq!(o.stall, StallState::Latched);
            assert!(o.inhibit.contains(Inhibit::DOOR.union(Inhibit::LATCHED)));
        }
    }
}

#[test]
fn a_pulse_while_running_clears_the_time_without_pulses() {
    let mut r = limits();
    r.max_retries = 0;
    let mut s = Supervisor::new(Some(r)).unwrap();
    for cycle in 0..20 {
        let start = cycle * 600;
        s.request_speed(Rpm::new(1000));
        assert_eq!(step(&mut s, start, Door::Closed, 0).drive, run(1000));
        s.request_speed(Rpm::new(0));
        let o = step(&mut s, start + 100, Door::Closed, u32::from(cycle % 2 == 1));
        assert_eq!(o.stall, StallState::Healthy);
    }
    for cycle in 20..23 {
        let start = cycle * 600;
        s.request_speed(Rpm::new(1000));
        assert_eq!(step(&mut s, start, Door::Closed, 0).drive, run(1000));
        s.request_speed(Rpm::new(0));
        let o = step(&mut s, start + 100, Door::Closed, 0);
        if cycle == 22 {
            assert_eq!(o.stall, StallState::Latched);
        }
    }
}

#[test]
fn pulses_while_stopped_are_no_sign_of_recovery() {
    let mut r = limits();
    r.max_retries = 0;
    let mut s = Supervisor::new(Some(r)).unwrap();
    for cycle in 0..3 {
        let start = cycle * 600;
        s.request_speed(Rpm::new(1000));
        assert_eq!(step(&mut s, start, Door::Closed, 1).drive, run(1000));
        s.request_speed(Rpm::new(0));
        let o = step(&mut s, start + 100, Door::Closed, 0);
        if cycle == 2 {
            assert_eq!(o.stall, StallState::Latched);
        }
    }
}

#[test]
fn a_late_look_is_a_stall_even_with_a_pulse() {
    let mut s = Supervisor::new(Some(limits())).unwrap();
    s.request_speed(Rpm::new(1000));
    step(&mut s, 0, Door::Closed, 0);
    let o = step(&mut s, 300, Door::Closed, 1);
    assert_eq!(o.drive, Drive::Stop);
    assert_eq!(o.stall, StallState::Backoff { attempt: 1 });
    assert_eq!(s.stall_attempts(), 1);
}

#[test]
fn a_gap_just_below_the_window_with_a_pulse_is_healthy() {
    let mut s = Supervisor::new(Some(limits())).unwrap();
    s.request_speed(Rpm::new(1000));
    step(&mut s, 0, Door::Closed, 0);
    let o = step(&mut s, 199, Door::Closed, 1);
    assert_eq!(o.drive, run(1000));
    assert_eq!(o.stall, StallState::Healthy);
    assert_eq!(s.stall_attempts(), 0);
}

#[test]
fn a_gap_does_not_count_as_a_healthy_run() {
    let mut s = Supervisor::new(Some(limits())).unwrap();
    s.request_speed(Rpm::new(1000));
    step(&mut s, 0, Door::Closed, 0);
    step(&mut s, 300, Door::Closed, 0);
    assert_eq!(s.stall_attempts(), 1);
    step(&mut s, 800, Door::Closed, 0);
    step(&mut s, 900, Door::Closed, 1);
    assert_eq!(step(&mut s, 1400, Door::Closed, 1).drive, Drive::Stop);
    assert_eq!(s.stall_attempts(), 2);
}

#[test]
fn a_stall_with_two_reasons_counts_once() {
    let mut s = Supervisor::new(Some(limits())).unwrap();
    s.request_speed(Rpm::new(1000));
    step(&mut s, 0, Door::Closed, 0);
    step(&mut s, 150, Door::Closed, 0);
    let o = step(&mut s, 500, Door::Closed, 0);
    assert_eq!(o.stall, StallState::Backoff { attempt: 1 });
    assert_eq!(s.stall_attempts(), 1);
}

#[test]
fn a_step_back_in_time_while_running_is_a_stall() {
    let mut s = Supervisor::new(Some(limits())).unwrap();
    s.request_speed(Rpm::new(100));
    step(&mut s, 1000, Door::Closed, 0);
    let o = step(&mut s, 999, Door::Closed, 1);
    assert_eq!(o.drive, Drive::Stop);
    assert_eq!(o.stall, StallState::Backoff { attempt: 1 });
    assert_eq!(s.stall_attempts(), 1);
}

#[test]
fn time_goes_back_until_it_passes_the_latest_time_seen() {
    let mut s = Supervisor::new(Some(limits())).unwrap();
    s.request_speed(Rpm::new(100));
    step(&mut s, 1000, Door::Closed, 0);
    s.request_speed(Rpm::new(0));
    step(&mut s, 1100, Door::Closed, 0);
    step(&mut s, 5000, Door::Closed, 0);
    s.request_speed(Rpm::new(100));
    assert_eq!(step(&mut s, 1600, Door::Closed, 0).drive, run(100));
    let o = step(&mut s, 1700, Door::Closed, 0);
    assert_eq!(o.drive, Drive::Stop);
    assert_eq!(o.stall, StallState::Backoff { attempt: 1 });
}

#[test]
fn a_step_back_in_time_does_not_shorten_the_retry_delay() {
    let p = limits();
    let mut s = Supervisor::new(Some(p)).unwrap();
    s.request_speed(Rpm::new(p.stall_threshold.get()));
    assert!(matches!(
        step(&mut s, 10_000, Door::Closed, 0).drive,
        Drive::Run(_)
    ));
    // The clock jumps back to zero: stop, one stall, backoff timed from 10 000.
    let out = step(&mut s, 0, Door::Closed, 1);
    assert_eq!(out.drive, Drive::Stop);
    assert_eq!(out.stall, StallState::Backoff { attempt: 1 });
    let backoff = u64::from(p.retry_backoff_ms);
    let out = step(&mut s, 10_000 + backoff - 1, Door::Closed, 0);
    assert_eq!(out.drive, Drive::Stop);
    assert_eq!(out.stall, StallState::Backoff { attempt: 1 });
    assert!(matches!(
        step(&mut s, 10_000 + backoff, Door::Closed, 0).drive,
        Drive::Run(_)
    ));
}

#[test]
fn a_pulse_at_the_stall_limit_comes_too_late() {
    let mut s = Supervisor::new(Some(limits())).unwrap();
    s.request_speed(Rpm::new(1000));
    step(&mut s, 0, Door::Closed, 0);
    step(&mut s, 150, Door::Closed, 0);
    assert_eq!(
        step(&mut s, 300, Door::Closed, 0).stall,
        StallState::Backoff { attempt: 1 }
    );
    assert_eq!(step(&mut s, 800, Door::Closed, 0).drive, run(1000));
    assert_eq!(step(&mut s, 900, Door::Closed, 1).drive, run(1000));
    assert_eq!(step(&mut s, 1099, Door::Closed, 0).drive, run(1000));
    let out = step(&mut s, 1100, Door::Closed, 1);
    assert_eq!(out.drive, Drive::Stop);
    assert_eq!(out.stall, StallState::Backoff { attempt: 2 });
    assert_eq!(s.stall_attempts(), 2);
}

#[test]
fn a_pulse_one_millisecond_before_the_limit_is_accepted() {
    let mut s = Supervisor::new(Some(limits())).unwrap();
    s.request_speed(Rpm::new(1000));
    step(&mut s, 0, Door::Closed, 0);
    step(&mut s, 100, Door::Closed, 1);
    let o = step(&mut s, 299, Door::Closed, 1);
    assert_eq!(o.drive, run(1000));
    assert_eq!(o.stall, StallState::Healthy);
    assert_eq!(s.stall_attempts(), 0);
}

#[test]
fn a_gap_of_exactly_the_window_is_a_stall() {
    let mut s = Supervisor::new(Some(limits())).unwrap();
    s.request_speed(Rpm::new(1000));
    step(&mut s, 0, Door::Closed, 0);
    let o = step(&mut s, 200, Door::Closed, 1);
    assert_eq!(o.drive, Drive::Stop);
    assert_eq!(o.stall, StallState::Backoff { attempt: 1 });
    assert_eq!(s.stall_attempts(), 1);
}

#[test]
fn a_step_back_in_time_while_stopped_does_not_shorten_the_interval() {
    let mut s = Supervisor::new(Some(limits())).unwrap();
    s.request_speed(Rpm::new(100));
    assert_eq!(step(&mut s, 1000, Door::Closed, 0).drive, run(100));
    s.request_speed(Rpm::new(0));
    assert_eq!(step(&mut s, 1100, Door::Closed, 0).drive, Drive::Stop);
    assert_eq!(step(&mut s, 100, Door::Closed, 0).drive, Drive::Stop);
    s.request_speed(Rpm::new(100));
    assert_eq!(step(&mut s, 1099, Door::Closed, 0).drive, Drive::Stop);
    assert_eq!(step(&mut s, 1599, Door::Closed, 0).drive, Drive::Stop);
    assert_eq!(s.stall_attempts(), 0);
    assert_eq!(step(&mut s, 1600, Door::Closed, 0).drive, run(100));
    assert_eq!(s.stall_attempts(), 0);
}

#[test]
fn supply_delay_neither_spends_nor_erases_the_pulseless_budget() {
    let mut s = Supervisor::new(Some(limits())).unwrap();
    s.request_speed(Rpm::new(600));
    let running =
        |s: &mut Supervisor, t| assert!(matches!(step(s, t, Door::Closed, 0).drive, Drive::Run(_)));
    running(&mut s, 0);
    running(&mut s, 150);
    s.drive_withheld();
    // The clock is still off. Tach noise cannot clear the 150 ms already spent.
    step(&mut s, 275, Door::Closed, 1);
    s.drive_withheld();
    running(&mut s, 300);
    running(&mut s, 449);
    assert_eq!(step(&mut s, 450, Door::Closed, 0).drive, Drive::Stop);
    assert_eq!(s.stall_attempts(), 1);
}
