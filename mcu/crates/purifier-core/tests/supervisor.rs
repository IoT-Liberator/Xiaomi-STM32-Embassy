//! Supervisor safety checks.
use purifier_core::*;

fn raw() -> MotorParamsRaw {
    MotorParamsRaw {
        min_run_hz: 100,
        max_hz: 2000,
        stall_threshold_hz: 500,
        spinup_grace_ms: 100,
        stall_window_ms: 200,
        retry_backoff_ms: 500,
        max_retries: 2,
        healthy_reset_ms: 400,
        min_change_interval_ms: 500,
    }
}
fn params() -> MotorParams {
    MotorParams::new(raw()).unwrap()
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
fn run(hz: u16) -> Drive {
    Drive::Run(core::num::NonZeroU16::new(hz).unwrap())
}

#[test]
fn r1_unknown_params_fail_closed() {
    let mut s = Supervisor::new(None);
    s.request(1000);
    let o = step(&mut s, 0, Door::Unknown, 0);
    assert_eq!(o.drive, Drive::Stop);
    assert!(
        o.inhibit
            .contains(Inhibit::PARAMS_UNKNOWN.union(Inhibit::DOOR))
    );
    assert_eq!(step(&mut s, 1000, Door::Closed, 0).drive, Drive::Stop);
}
#[test]
fn r2_door_edge_stops_immediately() {
    let mut s = Supervisor::new(Some(params()));
    s.request(1000);
    assert_eq!(step(&mut s, 0, Door::Open, 0).drive, Drive::Stop);
    assert_eq!(step(&mut s, 1, Door::Closed, 0).drive, run(1000));
    let o = step(&mut s, 2, Door::Unknown, 0);
    assert_eq!(o.drive, Drive::Stop);
    assert!(o.inhibit.contains(Inhibit::DOOR));
}
#[test]
fn r3_stop_immediate_and_counts_as_change() {
    let mut s = Supervisor::new(Some(params()));
    s.request(100);
    step(&mut s, 0, Door::Closed, 0);
    s.request(0);
    assert_eq!(step(&mut s, 1, Door::Closed, 0).drive, Drive::Stop);
    s.request(200);
    assert_eq!(step(&mut s, 500, Door::Closed, 0).drive, Drive::Stop);
    assert_eq!(step(&mut s, 501, Door::Closed, 0).drive, run(200));
}
#[test]
fn r4_clamp_latest_and_limit() {
    let mut s = Supervisor::new(Some(params()));
    s.request(1);
    assert_eq!(step(&mut s, 0, Door::Closed, 0).drive, run(100));
    s.request(200);
    assert_eq!(step(&mut s, 499, Door::Closed, 0).drive, run(100));
    s.request(u16::MAX);
    assert_eq!(step(&mut s, 500, Door::Closed, 0).drive, run(2000));
}
#[test]
fn r5_backoff_and_door_timers_are_independent() {
    let mut s = Supervisor::new(Some(params()));
    s.request(1000);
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
fn r6_boundary_pulse_and_bounded_retries() {
    let mut s = Supervisor::new(Some(params()));
    s.request(1000);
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
    s.request(0);
    step(&mut s, 5000, Door::Open, 0);
    s.request(1000);
    assert_eq!(
        step(&mut s, 6000, Door::Closed, 0).stall,
        StallState::Latched
    );
    assert!(s.clear_fault());
    assert_eq!(step(&mut s, 7000, Door::Open, 0).drive, Drive::Stop);
}
#[test]
fn r7_attempts_persist_through_stops_and_reset_after_healthy_run() {
    let mut s = Supervisor::new(Some(params()));
    s.request(1000);
    step(&mut s, 0, Door::Closed, 0);
    step(&mut s, 300, Door::Closed, 0);
    assert_eq!(s.stall_attempts(), 1);
    s.request(0);
    step(&mut s, 800, Door::Closed, 0);
    assert_eq!(s.stall_attempts(), 1);
    s.request(1000);
    step(&mut s, 801, Door::Closed, 0);
    step(&mut s, 901, Door::Closed, 1);
    step(&mut s, 1000, Door::Closed, 1);
    step(&mut s, 1100, Door::Closed, 1);
    step(&mut s, 1200, Door::Closed, 1);
    step(&mut s, 1301, Door::Closed, 1);
    assert_eq!(s.stall_attempts(), 0);
}
#[test]
fn r8_time_saturates_and_same_time_is_safe() {
    assert_eq!(
        Instant::from_millis(1).millis_since(Instant::from_millis(2)),
        0
    );
    let mut s = Supervisor::new(Some(params()));
    s.request(100);
    step(&mut s, u64::MAX, Door::Closed, 0);
    s.request(200);
    assert_eq!(step(&mut s, u64::MAX, Door::Closed, 0).drive, run(100));
    assert_eq!(step(&mut s, 0, Door::Closed, 0).drive, Drive::Stop);
}
#[test]
fn r9_below_threshold_does_not_stall() {
    let mut s = Supervisor::new(Some(params()));
    s.request(499);
    step(&mut s, 0, Door::Closed, 0);
    assert_eq!(step(&mut s, 100_000, Door::Closed, 0).drive, run(499));
}
#[test]
fn r10_rejects_each_invalid_parameter_rule() {
    let mut r = raw();
    r.min_run_hz = 0;
    assert_eq!(MotorParams::new(r), Err(ParamsError::Frequency));
    r = raw();
    r.stall_threshold_hz = r.max_hz + 1;
    assert_eq!(MotorParams::new(r), Err(ParamsError::Frequency));
    r = raw();
    r.stall_window_ms = 0;
    assert_eq!(MotorParams::new(r), Err(ParamsError::StallWindow));
    r = raw();
    r.min_change_interval_ms = 499;
    assert_eq!(MotorParams::new(r), Err(ParamsError::ChangeInterval));
    r = raw();
    r.retry_backoff_ms = 499;
    assert_eq!(MotorParams::new(r), Err(ParamsError::Backoff));
    r = raw();
    r.healthy_reset_ms = 199;
    assert_eq!(MotorParams::new(r), Err(ParamsError::HealthyReset));
    r = raw();
    r.max_retries = 11;
    assert_eq!(MotorParams::new(r), Err(ParamsError::MaxRetries));
}

#[test]
fn r6_frequency_change_does_not_restart_grace_and_zero_retries_latch() {
    let mut r = raw();
    r.max_retries = 0;
    r.spinup_grace_ms = 600;
    let mut s = Supervisor::new(Some(MotorParams::new(r).unwrap()));
    s.request(1000);
    step(&mut s, 0, Door::Closed, 0);
    s.request(1200);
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
fn r7_clear_fault_is_a_no_op_unless_latched() {
    fn run_to_latch(poll: bool) -> (u64, u8) {
        let mut s = Supervisor::new(Some(params()));
        let mut now = 0;
        loop {
            s.request(1000);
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
        let mut r = raw();
        r.max_retries = 1;
        let mut s = Supervisor::new(Some(MotorParams::new(r).unwrap()));
        for cycle in 0..6 {
            let start = cycle * 600;
            s.request(1000);
            if poll {
                assert!(!s.clear_fault());
            }
            assert_eq!(step(&mut s, start, Door::Closed, 0).drive, run(1000));
            s.request(0);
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
fn r12_request_toggle_cannot_hide_a_locked_rotor() {
    let mut r = raw();
    r.max_retries = 1;
    let mut s = Supervisor::new(Some(MotorParams::new(r).unwrap()));
    for cycle in 0..6 {
        let start = cycle * 600;
        s.request(1000);
        assert_eq!(step(&mut s, start, Door::Closed, 0).drive, run(1000));
        s.request(0);
        let o = step(&mut s, start + 100, Door::Closed, 0);
        if cycle == 2 {
            assert_eq!(o.stall, StallState::Backoff { attempt: 1 });
        }
        if cycle == 5 {
            assert_eq!(o.stall, StallState::Latched);
        }
        assert_eq!(o.drive, Drive::Stop);
    }
    s.request(1000);
    assert_eq!(
        step(&mut s, 5000, Door::Closed, 0).stall,
        StallState::Latched
    );
}

#[test]
fn r12_door_cycling_cannot_hide_a_locked_rotor() {
    let mut r = raw();
    r.max_retries = 0;
    let mut s = Supervisor::new(Some(MotorParams::new(r).unwrap()));
    s.request(1000);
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
fn r12_pulse_resets_budget() {
    let mut r = raw();
    r.max_retries = 0;
    let mut s = Supervisor::new(Some(MotorParams::new(r).unwrap()));
    for cycle in 0..20 {
        let start = cycle * 600;
        s.request(1000);
        assert_eq!(step(&mut s, start, Door::Closed, 0).drive, run(1000));
        s.request(0);
        let o = step(&mut s, start + 100, Door::Closed, u32::from(cycle % 2 == 1));
        assert_eq!(o.stall, StallState::Healthy);
    }
    for cycle in 20..23 {
        let start = cycle * 600;
        s.request(1000);
        assert_eq!(step(&mut s, start, Door::Closed, 0).drive, run(1000));
        s.request(0);
        let o = step(&mut s, start + 100, Door::Closed, 0);
        if cycle == 22 {
            assert_eq!(o.stall, StallState::Latched);
        }
    }
}

#[test]
fn r12_pulses_while_stopped_are_ignored() {
    let mut r = raw();
    r.max_retries = 0;
    let mut s = Supervisor::new(Some(MotorParams::new(r).unwrap()));
    for cycle in 0..3 {
        let start = cycle * 600;
        s.request(1000);
        assert_eq!(step(&mut s, start, Door::Closed, 1).drive, run(1000));
        s.request(0);
        let o = step(&mut s, start + 100, Door::Closed, 0);
        if cycle == 2 {
            assert_eq!(o.stall, StallState::Latched);
        }
    }
}

#[test]
fn r13_late_pulse_after_gap_is_a_stall() {
    let mut s = Supervisor::new(Some(params()));
    s.request(1000);
    step(&mut s, 0, Door::Closed, 0);
    let o = step(&mut s, 300, Door::Closed, 1);
    assert_eq!(o.drive, Drive::Stop);
    assert_eq!(o.stall, StallState::Backoff { attempt: 1 });
    assert_eq!(s.stall_attempts(), 1);
}

#[test]
fn r13_gap_just_below_window_with_pulse_is_healthy() {
    let mut s = Supervisor::new(Some(params()));
    s.request(1000);
    step(&mut s, 0, Door::Closed, 0);
    let o = step(&mut s, 199, Door::Closed, 1);
    assert_eq!(o.drive, run(1000));
    assert_eq!(o.stall, StallState::Healthy);
    assert_eq!(s.stall_attempts(), 0);
}

#[test]
fn r13_gap_cannot_satisfy_healthy_reset() {
    let mut s = Supervisor::new(Some(params()));
    s.request(1000);
    step(&mut s, 0, Door::Closed, 0);
    step(&mut s, 300, Door::Closed, 0);
    assert_eq!(s.stall_attempts(), 1);
    step(&mut s, 800, Door::Closed, 0);
    step(&mut s, 900, Door::Closed, 1);
    assert_eq!(step(&mut s, 1400, Door::Closed, 1).drive, Drive::Stop);
    assert_eq!(s.stall_attempts(), 2);
}

#[test]
fn r13_overlapping_stall_conditions_count_once() {
    let mut s = Supervisor::new(Some(params()));
    s.request(1000);
    step(&mut s, 0, Door::Closed, 0);
    step(&mut s, 150, Door::Closed, 0);
    let o = step(&mut s, 500, Door::Closed, 0);
    assert_eq!(o.stall, StallState::Backoff { attempt: 1 });
    assert_eq!(s.stall_attempts(), 1);
}

#[test]
fn r14_backwards_time_stops_and_counts_a_stall() {
    let mut s = Supervisor::new(Some(params()));
    s.request(100);
    step(&mut s, 1000, Door::Closed, 0);
    let o = step(&mut s, 999, Door::Closed, 1);
    assert_eq!(o.drive, Drive::Stop);
    assert_eq!(o.stall, StallState::Backoff { attempt: 1 });
    assert_eq!(s.stall_attempts(), 1);
}

#[test]
fn r14_previous_step_does_not_move_backwards() {
    let mut s = Supervisor::new(Some(params()));
    s.request(100);
    step(&mut s, 1000, Door::Closed, 0);
    s.request(0);
    step(&mut s, 1100, Door::Closed, 0);
    step(&mut s, 5000, Door::Closed, 0);
    s.request(100);
    assert_eq!(step(&mut s, 1600, Door::Closed, 0).drive, run(100));
    let o = step(&mut s, 1700, Door::Closed, 0);
    assert_eq!(o.drive, Drive::Stop);
    assert_eq!(o.stall, StallState::Backoff { attempt: 1 });
}

#[test]
fn r14_backwards_glitch_cannot_shorten_backoff_or_rate_limit() {
    let p = params();
    let mut s = Supervisor::new(Some(p));
    s.request(p.stall_threshold_hz());
    assert!(matches!(
        step(&mut s, 10_000, Door::Closed, 0).drive,
        Drive::Run(_)
    ));
    // The clock jumps back to zero: stop, one stall, backoff timed from 10 000.
    let out = step(&mut s, 0, Door::Closed, 1);
    assert_eq!(out.drive, Drive::Stop);
    assert_eq!(out.stall, StallState::Backoff { attempt: 1 });
    let backoff = u64::from(p.retry_backoff_ms());
    let out = step(&mut s, 10_000 + backoff - 1, Door::Closed, 0);
    assert_eq!(out.drive, Drive::Stop);
    assert_eq!(out.stall, StallState::Backoff { attempt: 1 });
    assert!(matches!(
        step(&mut s, 10_000 + backoff, Door::Closed, 0).drive,
        Drive::Run(_)
    ));
}

#[test]
fn r6_pulse_at_deadline_does_not_hide_expiry() {
    let mut s = Supervisor::new(Some(params()));
    s.request(1000);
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
fn r6_pulse_one_ms_before_deadline_is_accepted() {
    let mut s = Supervisor::new(Some(params()));
    s.request(1000);
    step(&mut s, 0, Door::Closed, 0);
    step(&mut s, 100, Door::Closed, 1);
    let o = step(&mut s, 299, Door::Closed, 1);
    assert_eq!(o.drive, run(1000));
    assert_eq!(o.stall, StallState::Healthy);
    assert_eq!(s.stall_attempts(), 0);
}

#[test]
fn r13_gap_exactly_window_is_stall() {
    let mut s = Supervisor::new(Some(params()));
    s.request(1000);
    step(&mut s, 0, Door::Closed, 0);
    let o = step(&mut s, 200, Door::Closed, 1);
    assert_eq!(o.drive, Drive::Stop);
    assert_eq!(o.stall, StallState::Backoff { attempt: 1 });
    assert_eq!(s.stall_attempts(), 1);
}

#[test]
fn r14_backwards_time_while_stopped_cannot_bypass_rate_limit() {
    let mut s = Supervisor::new(Some(params()));
    s.request(100);
    assert_eq!(step(&mut s, 1000, Door::Closed, 0).drive, run(100));
    s.request(0);
    assert_eq!(step(&mut s, 1100, Door::Closed, 0).drive, Drive::Stop);
    assert_eq!(step(&mut s, 100, Door::Closed, 0).drive, Drive::Stop);
    s.request(100);
    assert_eq!(step(&mut s, 1099, Door::Closed, 0).drive, Drive::Stop);
    assert_eq!(step(&mut s, 1599, Door::Closed, 0).drive, Drive::Stop);
    assert_eq!(s.stall_attempts(), 0);
    assert_eq!(step(&mut s, 1600, Door::Closed, 0).drive, run(100));
    assert_eq!(s.stall_attempts(), 0);
}
