//! Settings requests, speed table validation and motor demand.
use proptest::prelude::*;
use purifier_core::{Controller, Mode, MotorParams, MotorParamsRaw, Reject, Request, SpeedTable};
mod common;
use common::{motor, raw, settings};

fn requests() -> impl Strategy<Value = Request> {
    prop_oneof![
        any::<bool>().prop_map(Request::SetPower),
        (0u8..4).prop_map(|n| Request::SetMode(mode(n))),
        any::<u8>().prop_map(Request::SetFanLevel),
        any::<u8>().prop_map(Request::SetFavoriteLevel),
        any::<bool>().prop_map(Request::SetChildLock),
        any::<bool>().prop_map(Request::SetBuzzer),
        any::<u8>().prop_map(Request::SetBrightness)
    ]
}

fn mode(number: u8) -> Mode {
    match number {
        0 => Mode::Auto,
        1 => Mode::Sleep,
        2 => Mode::Favorite,
        _ => Mode::Manual,
    }
}

fn controller() -> Controller {
    Controller::new(settings(), SpeedTable::new(raw(), motor()))
}

proptest! {
    #[test]
    fn a_request_twice_changes_nothing_more_and_a_refused_one_nothing(request in requests()) {
        let mut ctl = controller();
        let before = ctl.settings();
        match ctl.apply(request) {
            Ok(_) => {
                let after = ctl.settings();
                prop_assert_eq!(ctl.apply(request), Ok(false));
                prop_assert_eq!(ctl.settings(), after);
            }
            Err(e) => {
                prop_assert_eq!(e, Reject::OutOfRange);
                prop_assert_eq!(ctl.settings(), before);
            }
        }
    }

    #[test]
    fn the_speed_is_0_exactly_when_off_or_without_a_table(
        power in any::<bool>(),
        present in any::<bool>(),
        mode_number in 0u8..4,
        pm in proptest::option::of(any::<u16>()),
        level in 1u8..=3,
        fav in 0u8..=14,
    ) {
        let mut s = settings();
        s.power = power;
        s.mode = mode(mode_number);
        s.fan_level = level;
        s.favorite_level = fav;
        let table = present.then(|| SpeedTable::new(raw(), motor()).unwrap());
        let hz = Controller::new(s, table).demand_hz(0, pm);
        prop_assert_eq!(hz == 0, !power || !present);
        if power && present {
            match s.mode {
                Mode::Sleep => prop_assert_eq!(hz, 400),
                Mode::Manual => prop_assert!([600, 1000, 1600].contains(&hz)),
                Mode::Auto => {
                    prop_assert!([600, 800, 1000, 1600, 2400, 2600, 2800].contains(&hz));
                }
                Mode::Favorite => prop_assert!((400..=2400).contains(&hz)),
            }
        }
    }

    #[test]
    fn more_dust_never_slows_auto_down(a in any::<u16>(), b in any::<u16>()) {
        let mut ctl = controller();
        prop_assert!(ctl.demand_hz(0, Some(a.min(b))) <= ctl.demand_hz(0, Some(a.max(b))));
    }

    #[test]
    fn a_higher_favorite_level_is_never_slower(a in 0u8..=14, b in 0u8..=14) {
        let mut ctl = controller();
        ctl.apply(Request::SetMode(Mode::Favorite)).unwrap();
        let mut hz = |level| {
            ctl.apply(Request::SetFavoriteLevel(level)).unwrap();
            ctl.demand_hz(0, None)
        };
        prop_assert!(hz(a.min(b)) <= hz(a.max(b)));
        prop_assert_eq!((hz(0), hz(14)), (400, 2400));
    }

    #[test]
    fn a_speed_table_that_breaks_one_rule_is_refused(
        rule in 0usize..8,
        threshold in any::<u16>(),
    ) {
        let mut t = raw();
        match rule {
            0 => t.manual_hz[0] = 0,
            1 => t.sleep_hz = 0,
            2 => t.favorite_hz[3] = 0,
            3 => t.auto_no_reading_hz = 0,
            4 => t.auto_steps[0].hz = 0,
            5 => t.manual_hz = [600, 500, 1600],
            6 => t.favorite_hz[0] = 2401,
            _ => t.auto_steps[1].hz = 1,
        }
        prop_assert!(SpeedTable::new(t, motor()).is_none());
        let mut t = raw();
        t.auto_steps[0].pm25_at_least = threshold.saturating_add(1);
        prop_assert!(SpeedTable::new(t, motor()).is_none());
        let mut t = raw();
        t.auto_steps[2].pm25_at_least = t.auto_steps[1].pm25_at_least;
        prop_assert!(SpeedTable::new(t, motor()).is_none());
        prop_assert!(SpeedTable::new(raw(), motor()).is_some());
    }

    #[test]
    fn a_speed_table_is_valid_exactly_within_the_motor_limits(
        min in 1u16..=500,
        max in 2000u16..=4000,
    ) {
        let motor = MotorParams::new(MotorParamsRaw {
            min_run_hz: min,
            max_hz: max,
            stall_threshold_hz: min,
            spinup_grace_ms: 1000,
            stall_window_ms: 1000,
            retry_backoff_ms: 2000,
            max_retries: 2,
            healthy_reset_ms: 10000,
            min_change_interval_ms: 500,
        })
        .unwrap();
        prop_assert_eq!(SpeedTable::new(raw(), motor).is_some(), min <= 400 && max >= 2800);
    }
}
