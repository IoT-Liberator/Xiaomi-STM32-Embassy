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
    fn fixed_speed_exists_only_in_a_fixed_mode_with_power_and_calibration(
        power in any::<bool>(),
        present in any::<bool>(),
        mode_number in 0u8..4,
        level in 1u8..=3,
        fav in 0u8..=14,
    ) {
        let mut s = settings();
        s.power = power;
        s.mode = mode(mode_number);
        s.fan_level = level;
        s.favorite_level = fav;
        let table = present.then(|| SpeedTable::new(raw(), motor()).unwrap());
        let hz = Controller::new(s, table)
            .fixed_demand()
            .map(purifier_core::profile::Rpm::whole_hz);
        prop_assert_eq!(
            hz.is_some(), power && present && matches!(s.mode, Mode::Manual | Mode::Favorite)
        );
        if let Some(hz) = hz {
            match s.mode {
                Mode::Manual => prop_assert!([600, 1000, 1600].contains(&hz)),
                _ => prop_assert!((400..=2400).contains(&hz)),
            }
        }
    }

    #[test]
    fn a_higher_favorite_level_is_never_slower(a in 0u8..=14, b in 0u8..=14) {
        let mut ctl = controller();
        ctl.apply(Request::SetMode(Mode::Favorite)).unwrap();
        let mut hz = |level| {
            ctl.apply(Request::SetFavoriteLevel(level)).unwrap();
            ctl.fixed_demand().unwrap().whole_hz()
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
            3 => t.indicator_limits[0] = 0,
            4 => t.auto_hz[0] = 0,
            5 => t.manual_hz = [600, 500, 1600],
            6 => t.favorite_hz[0] = 2401,
            _ => t.auto_hz[1] = 599,
        }
        prop_assert!(SpeedTable::new(t, motor()).is_none());
        let mut t = raw();
        t.indicator_limits[0] = threshold.max(t.indicator_limits[1]);
        prop_assert!(SpeedTable::new(t, motor()).is_none());
        let mut t = raw();
        t.indicator_limits[2] = t.indicator_limits[1];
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
