//! Properties of settings requests, table validation and demand.
use proptest::prelude::*;
use purifier_core::{
    AutoStep, Controller, Mode, Reject, Request, Settings, SpeedTable, SpeedTableRaw,
};
fn motor() -> purifier_core::MotorParams {
    purifier_core::MotorParams::new(purifier_core::MotorParamsRaw {
        min_run_hz: 200,
        max_hz: 3200,
        stall_threshold_hz: 200,
        spinup_grace_ms: 1000,
        stall_window_ms: 1000,
        retry_backoff_ms: 2000,
        max_retries: 2,
        healthy_reset_ms: 10000,
        min_change_interval_ms: 500,
    })
    .unwrap()
}
fn raw() -> SpeedTableRaw {
    SpeedTableRaw {
        manual_hz: [600, 1000, 1600],
        sleep_hz: 400,
        favorite_hz: [
            400, 542, 685, 828, 971, 1114, 1257, 1400, 1542, 1685, 1828, 1971, 2114, 2257, 2400,
        ],
        auto_steps: [
            AutoStep {
                pm25_at_least: 0,
                hz: 600,
            },
            AutoStep {
                pm25_at_least: 36,
                hz: 1000,
            },
            AutoStep {
                pm25_at_least: 76,
                hz: 1600,
            },
            AutoStep {
                pm25_at_least: 116,
                hz: 2400,
            },
            AutoStep {
                pm25_at_least: 156,
                hz: 2600,
            },
            AutoStep {
                pm25_at_least: 196,
                hz: 2800,
            },
        ],
        auto_hysteresis: 0,
        auto_low_hz: None,
        auto_no_reading_hz: 1000,
    }
}
fn initial() -> Settings {
    Settings {
        power: true,
        mode: Mode::Auto,
        fan_level: 1,
        favorite_level: 0,
        child_lock: false,
        buzzer: true,
        brightness: 2,
    }
}
fn requests() -> impl Strategy<Value = Request> {
    prop_oneof![
        any::<bool>().prop_map(Request::SetPower),
        (0u8..4).prop_map(|n| Request::SetMode(match n {
            0 => Mode::Auto,
            1 => Mode::Sleep,
            2 => Mode::Favorite,
            _ => Mode::Manual,
        })),
        any::<u8>().prop_map(Request::SetFanLevel),
        any::<u8>().prop_map(Request::SetFavoriteLevel),
        any::<bool>().prop_map(Request::SetChildLock),
        any::<bool>().prop_map(Request::SetBuzzer),
        any::<u8>().prop_map(Request::SetBrightness)
    ]
}
proptest! {
    #[test]
    fn requests_are_idempotent_and_rejection_is_atomic(request in requests()) {
        let mut ctl = Controller::new(initial(), SpeedTable::new(raw(), motor()));
        let before = ctl.settings();
        match ctl.apply(request) {
            Ok(_) => { let after = ctl.settings(); prop_assert_eq!(ctl.apply(request), Ok(false)); prop_assert_eq!(ctl.settings(),after); },
            Err(e) => { prop_assert_eq!(e, Reject::OutOfRange); prop_assert_eq!(ctl.settings(),before); }
        }
    }
    #[test]
    fn demand_is_positive_exactly_when_enabled(power in any::<bool>(), present in any::<bool>(), mode in 0u8..4, pm in proptest::option::of(any::<u16>()), level in 1u8..=3, fav in 0u8..=14) {
        let mut s=initial(); s.power=power; s.mode=match mode {0=>Mode::Auto,1=>Mode::Sleep,2=>Mode::Favorite,_=>Mode::Manual}; s.fan_level=level; s.favorite_level=fav;
        let mut ctl=Controller::new(s, if present { SpeedTable::new(raw(), motor()) } else {None});
        let hz=ctl.demand_hz(0, pm); prop_assert_eq!(hz == 0, !power || !present);
        if power && present { match s.mode { Mode::Sleep => prop_assert_eq!(hz,400), Mode::Manual => prop_assert!([600,1000,1600].contains(&hz)), Mode::Auto => prop_assert!([600,1000,1600,2400,2600,2800].contains(&hz)), Mode::Favorite => prop_assert!((400..=2400).contains(&hz)) } }
    }
    #[test]
    fn auto_monotone(a in any::<u16>(), b in any::<u16>()) {
        let mut ctl=Controller::new(initial(),SpeedTable::new(raw(), motor()));
        prop_assert!(ctl.demand_hz(0, Some(a.min(b))) <= ctl.demand_hz(0, Some(a.max(b))));
    }
    #[test]
    fn favorite_monotone_and_endpoints(a in 0u8..=14, b in 0u8..=14) {
        let mut s=initial(); s.mode=Mode::Favorite;
        let mut ctl=Controller::new(s,SpeedTable::new(raw(), motor()));
        ctl.apply(Request::SetFavoriteLevel(a.min(b))).unwrap(); let low=ctl.demand_hz(0, None);
        ctl.apply(Request::SetFavoriteLevel(a.max(b))).unwrap(); prop_assert!(low <= ctl.demand_hz(0, None));
        ctl.apply(Request::SetFavoriteLevel(0)).unwrap(); prop_assert_eq!(ctl.demand_hz(0, None),400);
        ctl.apply(Request::SetFavoriteLevel(14)).unwrap(); prop_assert_eq!(ctl.demand_hz(0, None),2400);
    }
    #[test]
    fn validation_rejects_each_rule(zero in 0usize..8, threshold in any::<u16>()) {
        let mut t=raw();
        match zero {0=>t.manual_hz[0]=0,1=>t.sleep_hz=0,2=>t.favorite_hz[3]=0,3=>t.auto_no_reading_hz=0,4=>t.auto_steps[0].hz=0,5=>t.manual_hz=[600,500,1600],6=>t.favorite_hz[0]=2401,_=>t.auto_steps[1].hz=1}
        prop_assert!(SpeedTable::new(t, motor()).is_none());
        let mut t=raw(); t.auto_steps[0].pm25_at_least=threshold.saturating_add(1); prop_assert!(SpeedTable::new(t, motor()).is_none());
        let mut t=raw(); t.auto_steps[2].pm25_at_least=t.auto_steps[1].pm25_at_least; prop_assert!(SpeedTable::new(t, motor()).is_none());
        prop_assert!(SpeedTable::new(raw(), motor()).is_some());
    }
}

proptest! {
    #[test]
    fn table_is_valid_exactly_within_motor_bounds(min in 1u16..=500, max in 2000u16..=4000) {
        let motor = purifier_core::MotorParams::new(purifier_core::MotorParamsRaw {
            min_run_hz: min, max_hz: max, stall_threshold_hz: min,
            spinup_grace_ms: 1000, stall_window_ms: 1000, retry_backoff_ms: 2000,
            max_retries: 2, healthy_reset_ms: 10000, min_change_interval_ms: 500,
        }).unwrap();
        prop_assert_eq!(SpeedTable::new(raw(), motor).is_some(), min <= 400 && max >= 2800);
    }
}

fn plain(pm: u16) -> u16 {
    raw()
        .auto_steps
        .iter()
        .rfind(|s| s.pm25_at_least <= pm)
        .unwrap()
        .hz
}
proptest! {
    #[test]
    fn hysteresis_bounds_and_zero_matches_lookup(values in prop::collection::vec(any::<u16>(), 0..100), h in 0u16..36) {
        let mut t = raw();
        t.auto_hysteresis = h;
        let mut held = Controller::new(initial(), SpeedTable::new(t, motor()));
        let mut zero = Controller::new(initial(), SpeedTable::new(raw(), motor()));
        for pm in values {
            let actual = held.demand_hz(0, Some(pm));
            prop_assert!(plain(pm) <= actual && actual <= plain(pm.saturating_add(h)));
            prop_assert_eq!(zero.demand_hz(0, Some(pm)), plain(pm));
        }
    }
}

proptest! {
    #[test]
    fn no_chatter_within_band(index in 1usize..4, h in 0u16..36, values in prop::collection::vec(any::<u16>(), 0..100)) {
        let mut table = raw();
        table.auto_hysteresis = h;
        let step = table.auto_steps[index];
        let low = step.pm25_at_least - h;
        let high = table.auto_steps.get(index + 1).map_or(u16::MAX, |next| next.pm25_at_least - 1);
        let width = u32::from(high) - u32::from(low) + 1;
        let mut ctl = Controller::new(initial(), SpeedTable::new(table, motor()));
        prop_assert_eq!(ctl.demand_hz(0, Some(step.pm25_at_least)), step.hz);
        for v in values {
            let pm = u16::try_from(u32::from(low) + u32::from(v) % width).unwrap();
            prop_assert_eq!(ctl.demand_hz(0, Some(pm)), step.hz);
        }
    }
}
