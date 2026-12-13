//! Supervisor safety checks.
use proptest::prelude::*;
use purifier_core::*;

type Action = (u16, u8, u32, u16, bool);
fn params(
    min: u16,
    spread: u16,
    offset: u16,
    window: u16,
    interval: u16,
    retries: u8,
    grace: u16,
) -> MotorParams {
    let max = min.saturating_add(spread);
    let threshold = min.saturating_add(offset.min(spread));
    let interval = u32::from(interval) + 500;
    let window = u32::from(window) + 1;
    MotorParams::new(MotorParamsRaw {
        min_run_hz: min,
        max_hz: max,
        stall_threshold_hz: threshold,
        spinup_grace_ms: u32::from(grace),
        stall_window_ms: window,
        retry_backoff_ms: interval,
        max_retries: retries % 11,
        healthy_reset_ms: window * 2,
        min_change_interval_ms: interval,
    })
    .unwrap()
}
fn actions() -> impl Strategy<Value = Vec<Action>> {
    prop::collection::vec(
        (
            0_u16..=5000,
            0_u8..=2,
            any::<u32>(),
            any::<u16>(),
            any::<bool>(),
        ),
        1..100,
    )
}
fn settings() -> impl Strategy<Value = (u16, u16, u16, u16, u16, u8, u16)> {
    (
        1_u16..=30000,
        0_u16..=30000,
        any::<u16>(),
        0_u16..=5000,
        0_u16..=5000,
        any::<u8>(),
        any::<u16>(),
    )
}
fn door(n: u8) -> Door {
    match n {
        0 => Door::Closed,
        1 => Door::Open,
        _ => Door::Unknown,
    }
}
#[derive(Default)]
struct Observed {
    runs: usize,
    holds: usize,
    latches: usize,
}

fn check_sequence(
    p: MotorParams,
    present: bool,
    sequence: &[Action],
) -> Result<Observed, TestCaseError> {
    let mut s = Supervisor::new(present.then_some(p));
    let mut now = 0_u64;
    let mut last_change = None;
    let mut previous: Drive = Drive::Stop;
    let mut latched = false;
    let mut observed = Observed::default();
    for &(advance, d, pulses, request, clear) in sequence {
        now = now.saturating_add(u64::from(advance));
        s.request(request);
        if clear && s.clear_fault() {
            latched = false;
        }
        let input = Inputs {
            door: door(d),
            tach_pulses: pulses,
        };
        let out = s.step(Instant::from_millis(now), input);
        prop_assert_eq!(s.output(), out);
        if input.door != Door::Closed {
            prop_assert_eq!(out.drive, Drive::Stop);
        }
        if !present {
            prop_assert_eq!(out.drive, Drive::Stop);
        }
        if let Drive::Run(hz) = out.drive {
            observed.runs += 1;
            prop_assert!(hz.get() >= p.min_run_hz() && hz.get() <= p.max_hz());
        }
        let desired = if request == 0 {
            0
        } else {
            request.clamp(p.min_run_hz(), p.max_hz())
        };
        let applied = match out.drive {
            Drive::Stop => 0,
            Drive::Run(hz) => hz.get(),
        };
        if present && out.inhibit.is_empty() && applied != desired {
            observed.holds += 1;
        }
        if latched {
            prop_assert_eq!(out.drive, Drive::Stop);
            prop_assert_eq!(out.stall, StallState::Latched);
        }
        latched |= out.stall == StallState::Latched;
        if out.stall == StallState::Latched {
            observed.latches += 1;
        }
        if previous != out.drive {
            if let (Drive::Run(_), Some(t)) = (out.drive, last_change) {
                prop_assert!(now - t >= u64::from(p.min_change_interval_ms()));
            }
            last_change = Some(now);
        }
        previous = out.drive;
    }
    Ok(observed)
}

#[test]
fn checker_is_not_vacuous() {
    let p = params(100, 1900, 400, 199, 0, 0, 100);
    let sequence = [
        (0, 0, 0, 100, false),
        (100, 0, 0, 1000, false),
        (400, 0, 0, 1000, false),
        (300, 0, 0, 1000, false),
    ];
    let observed = check_sequence(p, true, &sequence).unwrap();
    assert!(observed.runs > 0 && observed.holds > 0 && observed.latches > 0);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]
    #[test]
    fn p1_p3_p4_p5_p7_sequences(config in settings(), sequence in actions(), present in any::<bool>()) {
        let p = params(config.0, config.1, config.2, config.3, config.4, config.5, config.6);
        check_sequence(p, present, &sequence)?;
    }
    #[test]
    fn p2_unknown_params_never_run(sequence in actions()) {
        let mut s = Supervisor::new(None);
        let mut now = 0_u64;
        for (delta, d, pulses, req, clear) in sequence {
            now = now.saturating_add(u64::from(delta)); s.request(req);
            if clear { s.clear_fault(); }
            prop_assert_eq!(s.step(Instant::from_millis(now), Inputs { door: door(d), tach_pulses: pulses }).drive, Drive::Stop);
        }
    }
    #[test]
    fn p6_dead_tach_has_bounded_run_episodes(config in settings()) {
        let p = params(config.0, config.1, config.2, config.3, config.4, config.5, config.6);
        let mut s = Supervisor::new(Some(p)); s.request(p.stall_threshold_hz());
        let mut episodes = 0_u8; let mut previous: Drive = Drive::Stop;
        let mut now = 0_u64;
        loop {
            let o = s.step(Instant::from_millis(now), Inputs { door: Door::Closed, tach_pulses: 0 });
            if previous == Drive::Stop && matches!(o.drive, Drive::Run(_)) { episodes = episodes.saturating_add(1); }
            previous = o.drive;
            if o.stall == StallState::Latched { break; }
            let delta = if matches!(o.drive, Drive::Run(_)) {
                (u64::from(p.stall_window_ms()) / 2).max(1)
            } else { u64::from(p.retry_backoff_ms()) };
            now = now.saturating_add(delta);
        }
        prop_assert_eq!(episodes, p.max_retries() + 1);
        prop_assert_eq!(s.output().stall, StallState::Latched);
    }
    #[test]
    fn p5_latch_survives_arbitrary_events(config in settings(), sequence in actions()) {
        let p = params(config.0, config.1, config.2, config.3, config.4, 0, config.6);
        let mut s = Supervisor::new(Some(p));
        s.request(p.stall_threshold_hz());
        let mut now = 0_u64;
        s.step(Instant::from_millis(now), Inputs { door: Door::Closed, tach_pulses: 0 });
        now += u64::from(p.spinup_grace_ms()) + u64::from(p.stall_window_ms());
        prop_assert_eq!(s.step(Instant::from_millis(now), Inputs { door: Door::Closed, tach_pulses: 0 }).stall, StallState::Latched);
        for (delta, d, pulses, req, _) in sequence {
            now = now.saturating_add(u64::from(delta));
            s.request(req);
            let out = s.step(Instant::from_millis(now), Inputs { door: door(d), tach_pulses: pulses });
            prop_assert_eq!(out.drive, Drive::Stop);
            prop_assert_eq!(out.stall, StallState::Latched);
        }
    }

    #[test]
    fn p8_pulseless_run_is_bounded(config in settings(), sequence in prop::collection::vec((0_u16..=1000, 0_u8..=2, any::<u16>()), 1..500)) {
        let p = params(config.0, config.1, config.2, config.3, config.4, config.5, config.6);
        let mut s = Supervisor::new(Some(p));
        let budget = u64::from(p.spinup_grace_ms()) + u64::from(p.stall_window_ms());
        let bound = (u64::from(p.max_retries()) + 1) * (budget + 1000);
        let mut total = 0_u64;
        let mut now = 0_u64;
        let mut previous: Drive = Drive::Stop;
        for (delta, d, request) in sequence {
            if matches!(previous, Drive::Run(hz) if hz.get() >= p.stall_threshold_hz()) { total += u64::from(delta); }
            now += u64::from(delta);
            s.request(request);
            let out = s.step(Instant::from_millis(now), Inputs { door: door(d), tach_pulses: 0 });
            prop_assert!(total <= bound);
            if s.stall_attempts() > p.max_retries() { prop_assert_eq!(out.stall, StallState::Latched); }
            previous = out.drive;
        }
        // Exercise the bound even when random traffic happens to leave the motor off.
        // Every advance remains within D=1000 ms and every run is shorter than
        // the per-episode stall timeout, so only the cumulative rule can latch.
        if budget > 1 && p.stall_window_ms() > 1 {
            let run_ms = (budget - 1).min(1000).min(u64::from(p.stall_window_ms()) - 1);
            for _ in 0..1_000_000 {
                if s.output().stall == StallState::Latched { break; }
                s.request(0);
                let out = s.step(Instant::from_millis(now), Inputs { door: Door::Closed, tach_pulses: 0 });
                previous = out.drive;
                for _ in 0..6 {
                    now += 1000;
                    if matches!(previous, Drive::Run(hz) if hz.get() >= p.stall_threshold_hz()) { total += 1000; }
                    let out = s.step(Instant::from_millis(now), Inputs { door: Door::Closed, tach_pulses: 0 });
                    previous = out.drive;
                }
                s.request(p.stall_threshold_hz());
                let out = s.step(Instant::from_millis(now), Inputs { door: Door::Closed, tach_pulses: 0 });
                previous = out.drive;
                now += run_ms;
                if matches!(previous, Drive::Run(hz) if hz.get() >= p.stall_threshold_hz()) { total += run_ms; }
                s.request(0);
                let out = s.step(Instant::from_millis(now), Inputs { door: Door::Closed, tach_pulses: 0 });
                prop_assert!(total <= bound);
                if s.stall_attempts() > p.max_retries() { prop_assert_eq!(out.stall, StallState::Latched); }
            }
            prop_assert_eq!(s.output().stall, StallState::Latched);
        }
    }

    #[test]
    fn p9_polled_clears_preserve_pulseless_bound(config in settings(), sequence in prop::collection::vec((0_u16..=1000, 0_u8..=2, any::<u16>()), 1..500)) {
        let p = params(config.0, config.1, config.2, config.3, config.4, config.5, config.6);
        let bound = (u64::from(p.max_retries()) + 1) * (u64::from(p.spinup_grace_ms()) + u64::from(p.stall_window_ms()) + 1000);
        let mut s = Supervisor::new(Some(p));
        let mut total = 0_u64;
        let mut now = 0_u64;
        let mut previous: Drive = Drive::Stop;
        for (delta, d, request) in sequence {
            if s.clear_fault() { total = 0; }
            if matches!(previous, Drive::Run(hz) if hz.get() >= p.stall_threshold_hz()) { total += u64::from(delta); }
            now += u64::from(delta);
            s.request(request);
            let out = s.step(Instant::from_millis(now), Inputs { door: door(d), tach_pulses: 0 });
            prop_assert!(total <= bound);
            previous = out.drive;
        }
    }

}
