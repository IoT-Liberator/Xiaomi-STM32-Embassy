//! The rules of the motor supervisor (`docs/apps/purifier/motor-supervision.md`) under any sequence of inputs.
use proptest::prelude::*;
use purifier_core::*;
use purifier_core::{
    motor::{RpmLimits, Safety},
    profile::Rpm,
};

type Supervisor = purifier_core::RpmSupervisor;
type Drive = purifier_core::Drive<Rpm>;
type Output = purifier_core::Output<Rpm>;

/// Milliseconds since the last step, door, pulses, request, and whether to clear the fault.
type Action = (u16, u8, u32, u16, bool);
/// Milliseconds since the last step, door and request, without any pulse.
type PulselessAction = (u16, u8, u16);
/// Lowest speed, range above it, threshold above it, stall window, interval, retries and grace.
type Config = (u16, u16, u16, u16, u16, u8, u16);

fn params((min, spread, offset, window, interval, retries, grace): Config) -> RpmLimits {
    let max = min.saturating_add(spread);
    let threshold = min.saturating_add(offset.min(spread));
    let interval = u32::from(interval) + 500;
    let window = u32::from(window) + 1;
    RpmLimits {
        minimum: Rpm::new(min).unwrap(),
        maximum: Rpm::new(max).unwrap(),
        stall_threshold: Rpm::new(threshold).unwrap(),
        spinup_grace_ms: u32::from(grace),
        stall_window_ms: window,
        retry_backoff_ms: interval,
        max_retries: retries % 11,
        healthy_reset_ms: window * 2,
        min_change_interval_ms: interval,
    }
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
fn configs() -> impl Strategy<Value = Config> {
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
fn pulseless_actions() -> impl Strategy<Value = Vec<PulselessAction>> {
    prop::collection::vec((0_u16..=1000, 0_u8..=2, any::<u16>()), 1..500)
}
fn step(s: &mut Supervisor, now: u64, door: Door, tach_pulses: u32) -> Output {
    s.step(Instant::from_millis(now), Inputs { door, tach_pulses })
}
/// The drive runs fast enough for the stall watch.
fn monitored(drive: Drive, p: RpmLimits) -> bool {
    matches!(drive, Drive::Run(rpm) if rpm.get() >= p.stall_threshold.get())
}
/// The longest running time without a pulse before the fault latches, with steps of at most 1 s.
fn pulseless_bound(p: RpmLimits) -> u64 {
    let budget = u64::from(p.spinup_grace_ms) + u64::from(p.stall_window_ms);
    (u64::from(p.max_retries) + 1) * (budget + 1000)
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
    p: RpmLimits,
    present: bool,
    sequence: &[Action],
) -> Result<Observed, TestCaseError> {
    let mut s = Supervisor::new(present.then_some(p)).unwrap();
    let mut now = 0_u64;
    let mut last_change = None;
    let mut previous: Drive = Drive::Stop;
    let mut latched = false;
    let mut observed = Observed::default();
    for &(advance, d, pulses, request, clear) in sequence {
        now = now.saturating_add(u64::from(advance));
        s.request_speed(Rpm::new(request));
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
        if let Drive::Run(rpm) = out.drive {
            observed.runs += 1;
            prop_assert!(rpm.get() >= p.minimum.get() && rpm.get() <= p.maximum.get());
        }
        let desired = if request == 0 {
            0
        } else {
            request.clamp(p.minimum.get(), p.maximum.get())
        };
        let applied = match out.drive {
            Drive::Stop => 0,
            Drive::Run(rpm) => rpm.get(),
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
                prop_assert!(now - t >= u64::from(p.min_change_interval_ms));
            }
            last_change = Some(now);
        }
        previous = out.drive;
    }
    Ok(observed)
}

#[test]
fn the_checker_sees_runs_holds_and_latches() {
    let p = params((100, 1900, 400, 199, 0, 0, 100));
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
    fn any_sequence_of_inputs_keeps_the_supervisor_rules(
        config in configs(),
        sequence in actions(),
        present in any::<bool>(),
    ) {
        check_sequence(params(config), present, &sequence)?;
    }

    #[test]
    fn without_parameters_no_sequence_runs_the_motor(sequence in actions()) {
        let mut s = Supervisor::new(None).unwrap();
        let mut now = 0_u64;
        for (delta, d, pulses, req, clear) in sequence {
            now = now.saturating_add(u64::from(delta));
            s.request_speed(Rpm::new(req));
            if clear {
                s.clear_fault();
            }
            prop_assert_eq!(step(&mut s, now, door(d), pulses).drive, Drive::Stop);
        }
    }

    #[test]
    fn a_motor_without_pulses_starts_once_and_once_for_each_retry(config in configs()) {
        let p = params(config);
        let mut s = Supervisor::new(Some(p)).unwrap();
        s.request_speed(Rpm::new(p.stall_threshold.get()));
        let mut episodes = 0_u8;
        let mut previous: Drive = Drive::Stop;
        let mut now = 0_u64;
        loop {
            let o = step(&mut s, now, Door::Closed, 0);
            if previous == Drive::Stop && matches!(o.drive, Drive::Run(_)) {
                episodes = episodes.saturating_add(1);
            }
            previous = o.drive;
            if o.stall == StallState::Latched {
                break;
            }
            let delta = if matches!(o.drive, Drive::Run(_)) {
                (u64::from(p.stall_window_ms) / 2).max(1)
            } else {
                u64::from(p.retry_backoff_ms)
            };
            now = now.saturating_add(delta);
        }
        prop_assert_eq!(episodes, p.max_retries + 1);
        prop_assert_eq!(s.output().stall, StallState::Latched);
    }

    #[test]
    fn a_latched_fault_survives_any_event(config in configs(), sequence in actions()) {
        let (min, spread, offset, window, interval, _, grace) = config;
        let p = params((min, spread, offset, window, interval, 0, grace));
        let mut s = Supervisor::new(Some(p)).unwrap();
        s.request_speed(Rpm::new(p.stall_threshold.get()));
        let mut now = 0_u64;
        step(&mut s, now, Door::Closed, 0);
        now += u64::from(p.spinup_grace_ms) + u64::from(p.stall_window_ms);
        prop_assert_eq!(step(&mut s, now, Door::Closed, 0).stall, StallState::Latched);
        for (delta, d, pulses, req, _) in sequence {
            now = now.saturating_add(u64::from(delta));
            s.request_speed(Rpm::new(req));
            let out = step(&mut s, now, door(d), pulses);
            prop_assert_eq!(out.drive, Drive::Stop);
            prop_assert_eq!(out.stall, StallState::Latched);
        }
    }

    #[test]
    fn the_running_time_without_pulses_is_bounded(
        config in configs(),
        sequence in pulseless_actions(),
    ) {
        let p = params(config);
        let mut s = Supervisor::new(Some(p)).unwrap();
        let bound = pulseless_bound(p);
        let mut total = 0_u64;
        let mut now = 0_u64;
        let mut previous: Drive = Drive::Stop;
        for (delta, d, request) in sequence {
            if monitored(previous, p) {
                total += u64::from(delta);
            }
            now += u64::from(delta);
            s.request_speed(Rpm::new(request));
            let out = step(&mut s, now, door(d), 0);
            prop_assert!(total <= bound);
            if s.stall_attempts() > p.max_retries {
                prop_assert_eq!(out.stall, StallState::Latched);
            }
            previous = out.drive;
        }
        // Exercise the bound even when random traffic happens to leave the motor off.
        // No step is longer than 1000 ms and every run is shorter than
        // the per-episode stall timeout, so only the cumulative rule can latch.
        let budget = u64::from(p.spinup_grace_ms) + u64::from(p.stall_window_ms);
        if budget > 1 && p.stall_window_ms > 1 {
            let run_ms = (budget - 1).min(1000).min(u64::from(p.stall_window_ms) - 1);
            for _ in 0..1_000_000 {
                if s.output().stall == StallState::Latched {
                    break;
                }
                s.request_speed(Rpm::new(0));
                previous = step(&mut s, now, Door::Closed, 0).drive;
                for _ in 0..6 {
                    now += 1000;
                    if monitored(previous, p) {
                        total += 1000;
                    }
                    previous = step(&mut s, now, Door::Closed, 0).drive;
                }
                s.request_speed(Rpm::new(p.stall_threshold.get()));
                previous = step(&mut s, now, Door::Closed, 0).drive;
                now += run_ms;
                if monitored(previous, p) {
                    total += run_ms;
                }
                s.request_speed(Rpm::new(0));
                let out = step(&mut s, now, Door::Closed, 0);
                prop_assert!(total <= bound);
                if s.stall_attempts() > p.max_retries {
                    prop_assert_eq!(out.stall, StallState::Latched);
                }
            }
            prop_assert_eq!(s.output().stall, StallState::Latched);
        }
    }

    #[test]
    fn clearing_all_the_time_does_not_extend_the_running_time_without_pulses(
        config in configs(),
        sequence in pulseless_actions(),
    ) {
        let p = params(config);
        let bound = pulseless_bound(p);
        let mut s = Supervisor::new(Some(p)).unwrap();
        let mut total = 0_u64;
        let mut now = 0_u64;
        let mut previous: Drive = Drive::Stop;
        for (delta, d, request) in sequence {
            if s.clear_fault() {
                total = 0;
            }
            if monitored(previous, p) {
                total += u64::from(delta);
            }
            now += u64::from(delta);
            s.request_speed(Rpm::new(request));
            let out = step(&mut s, now, door(d), 0);
            prop_assert!(total <= bound);
            previous = out.drive;
        }
    }
}
