//! Control demand and validation tests.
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
fn settings() -> Settings {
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
#[test]
fn demand_and_requests() {
    let mut ctl = Controller::new(settings(), SpeedTable::new(raw(), motor()));
    assert_eq!(ctl.demand_hz(0, None), 1000);
    assert_eq!(ctl.demand_hz(0, Some(76)), 1600);
    let before = ctl.settings();
    assert_eq!(ctl.apply(Request::SetFanLevel(9)), Err(Reject::OutOfRange));
    assert_eq!(ctl.settings(), before);
    assert_eq!(ctl.apply(Request::SetMode(Mode::Favorite)), Ok(true));
    assert_eq!(ctl.apply(Request::SetMode(Mode::Favorite)), Ok(false));
    assert_eq!(ctl.demand_hz(0, None), 400);
    assert_eq!(ctl.apply(Request::SetFavoriteLevel(14)), Ok(true));
    assert_eq!(ctl.demand_hz(0, None), 2400);
    assert_eq!(ctl.apply(Request::SetPower(false)), Ok(true));
    assert_eq!(ctl.demand_hz(0, None), 0);
    assert_eq!(Controller::new(settings(), None).demand_hz(0, None), 0);
}
#[test]
fn table_and_favorite_speed_change_at_run_time() {
    let mut ctl = Controller::new(settings(), None);
    assert_eq!(ctl.demand_hz(0, None), 0);
    ctl.set_table(SpeedTable::new(raw(), motor()));
    assert_eq!(ctl.demand_hz(0, None), 1000);
    let mut slower = raw();
    slower.auto_no_reading_hz = 700;
    ctl.set_table(SpeedTable::new(slower, motor()));
    assert_eq!(ctl.demand_hz(0, None), 700);
    assert_eq!(ctl.apply(Request::SetMode(Mode::Favorite)), Ok(true));
    assert_eq!(ctl.demand_hz(0, None), 400);
    ctl.set_favorite_hz(Some(1234));
    assert_eq!(ctl.demand_hz(0, None), 1234);
    ctl.set_favorite_hz(None);
    assert_eq!(ctl.demand_hz(0, None), 400);
}

#[test]
fn invalid_tables_are_rejected() {
    let mut table = raw();
    table.manual_hz = [1, 2, 1];
    assert!(SpeedTable::new(table, motor()).is_none());
    let mut table = raw();
    table.auto_steps[1].pm25_at_least = 0;
    assert!(SpeedTable::new(table, motor()).is_none());
    let mut table = raw();
    table.sleep_hz = 0;
    assert!(SpeedTable::new(table, motor()).is_none());
}

#[test]
fn speed_fields_must_fit_motor_bounds() {
    assert!(SpeedTable::new(raw(), motor()).is_some());
    // Keep each table monotone so only the motor-range check can reject it.
    for (below, hz) in [(true, 199), (false, 3201)] {
        for index in 0..3 {
            let mut t = raw();
            if below {
                t.manual_hz.iter_mut().take(index + 1).for_each(|v| *v = hz);
            } else {
                t.manual_hz.iter_mut().skip(index).for_each(|v| *v = hz);
            }
            assert!(SpeedTable::new(t, motor()).is_none());
        }
        for index in 0..purifier_core::AUTO_STEPS {
            let mut t = raw();
            if below {
                t.auto_steps
                    .iter_mut()
                    .take(index + 1)
                    .for_each(|v| v.hz = hz);
            } else {
                t.auto_steps.iter_mut().skip(index).for_each(|v| v.hz = hz);
            }
            assert!(SpeedTable::new(t, motor()).is_none());
        }
        let mut t = raw();
        t.sleep_hz = hz;
        assert!(SpeedTable::new(t, motor()).is_none());
        let mut t = raw();
        t.auto_no_reading_hz = hz;
        assert!(SpeedTable::new(t, motor()).is_none());
        let mut t = raw();
        t.favorite_hz = [hz; 15];
        assert!(SpeedTable::new(t, motor()).is_none());
    }
    let mut t = raw();
    t.favorite_hz[0] = 199;
    assert!(SpeedTable::new(t, motor()).is_none());
    let mut t = raw();
    t.favorite_hz[14] = 3201;
    assert!(SpeedTable::new(t, motor()).is_none());
    let mut t = raw();
    t.favorite_hz[0] = 200;
    t.favorite_hz[14] = 3200;
    assert!(SpeedTable::new(t, motor()).is_some());
    // A level may not ask for less than the level below it.
    let mut t = raw();
    t.favorite_hz[8] = t.favorite_hz[7] - 1;
    assert!(SpeedTable::new(t, motor()).is_none());
    let mut t = raw();
    t.favorite_hz[8] = t.favorite_hz[7];
    assert!(SpeedTable::new(t, motor()).is_some());
}

#[test]
fn stale_pm_falls_back() {
    let mut ctl = Controller::new(settings(), SpeedTable::new(raw(), motor()));
    let mut tracker = purifier_core::Pm25Tracker::new(core::num::NonZeroU32::new(100).unwrap());
    tracker.update(purifier_core::Instant::from_millis(0), 76);
    assert_eq!(
        ctl.demand_hz(0, tracker.current(purifier_core::Instant::from_millis(99))),
        1600
    );
    assert_eq!(
        ctl.demand_hz(0, tracker.current(purifier_core::Instant::from_millis(100))),
        1000
    );
}

#[test]
fn hysteresis_boundaries_and_reset() {
    let mut t = raw();
    t.auto_hysteresis = 5;
    let mut ctl = Controller::new(settings(), SpeedTable::new(t, motor()));
    assert_eq!(ctl.demand_hz(0, Some(76)), 1600);
    assert_eq!(ctl.demand_hz(0, Some(71)), 1600);
    assert_eq!(ctl.demand_hz(0, Some(70)), 1000);
    assert_eq!(ctl.demand_hz(0, Some(76)), 1600);
    assert_eq!(ctl.demand_hz(0, None), 1000);
    assert_eq!(ctl.demand_hz(0, Some(71)), 1000);
    t.auto_hysteresis = 35;
    assert!(SpeedTable::new(t, motor()).is_some());
    t.auto_hysteresis = 36;
    assert!(SpeedTable::new(t, motor()).is_none());
}
#[test]
fn sensor_silence_boundaries_and_resume() {
    use purifier_core::{Instant, Pm25Tracker};
    let mut t = Pm25Tracker::new(core::num::NonZeroU32::new(100).unwrap());
    let at = Instant::from_millis;
    assert!(!t.silent(at(99)));
    assert_eq!(t.next_change(at(99)), Some(at(100)));
    assert!(t.silent(at(100)));
    assert_eq!(t.next_change(at(100)), None);
    t.update(at(200), 42);
    assert!(!t.silent(at(299)));
    assert!(t.silent(at(300)));
    t.update(at(301), 12);
    assert!(!t.silent(at(301)));
}

fn hysteretic_controller() -> Controller {
    let mut table = raw();
    table.auto_hysteresis = 5;
    Controller::new(settings(), SpeedTable::new(table, motor()))
}

#[test]
fn hysteresis_exact_falling_boundary() {
    for step in raw().auto_steps.iter().skip(1) {
        let mut ctl = hysteretic_controller();
        assert_eq!(ctl.demand_hz(0, Some(step.pm25_at_least)), step.hz);
        assert_eq!(ctl.demand_hz(0, Some(step.pm25_at_least - 5)), step.hz);
        assert!(ctl.demand_hz(0, Some(step.pm25_at_least - 6)) < step.hz);
    }
}
#[test]
fn hysteresis_drop_can_skip_steps() {
    let mut ctl = hysteretic_controller();
    assert_eq!(ctl.demand_hz(0, Some(116)), 2400);
    assert_eq!(ctl.demand_hz(0, Some(0)), 600);
}
#[test]
fn hysteresis_rising_is_immediate() {
    let mut ctl = hysteretic_controller();
    assert_eq!(ctl.demand_hz(0, Some(0)), 600);
    for step in raw().auto_steps.iter().skip(1) {
        assert_eq!(ctl.demand_hz(0, Some(step.pm25_at_least)), step.hz);
    }
}
#[test]
fn none_reading_resets_hysteresis() {
    let mut ctl = hysteretic_controller();
    assert_eq!(ctl.demand_hz(0, Some(76)), 1600);
    assert_eq!(ctl.demand_hz(0, None), 1000);
    assert_eq!(ctl.demand_hz(0, Some(71)), 1000);
}
#[test]
fn mode_or_power_excursion_resets_hysteresis() {
    let mut ctl = hysteretic_controller();
    assert_eq!(ctl.demand_hz(0, Some(76)), 1600);
    ctl.apply(Request::SetMode(Mode::Manual)).unwrap();
    assert_eq!(ctl.demand_hz(0, Some(71)), 600);
    ctl.apply(Request::SetMode(Mode::Auto)).unwrap();
    assert_eq!(ctl.demand_hz(0, Some(71)), 1000);
    assert_eq!(ctl.demand_hz(0, Some(76)), 1600);
    ctl.apply(Request::SetPower(false)).unwrap();
    assert_eq!(ctl.demand_hz(0, Some(71)), 0);
    ctl.apply(Request::SetPower(true)).unwrap();
    assert_eq!(ctl.demand_hz(0, Some(71)), 1000);
}
#[test]
fn back_to_back_mode_or_power_excursion_resets_hysteresis() {
    let mut ctl = hysteretic_controller();
    assert_eq!(ctl.demand_hz(0, Some(76)), 1600);
    assert!(!ctl.apply(Request::SetMode(Mode::Auto)).unwrap());
    assert_eq!(ctl.demand_hz(0, Some(71)), 1600);
    ctl.apply(Request::SetMode(Mode::Manual)).unwrap();
    ctl.apply(Request::SetMode(Mode::Auto)).unwrap();
    assert_eq!(ctl.demand_hz(0, Some(71)), 1000);
    assert_eq!(ctl.demand_hz(0, Some(76)), 1600);
    ctl.apply(Request::SetPower(false)).unwrap();
    ctl.apply(Request::SetPower(true)).unwrap();
    assert_eq!(ctl.demand_hz(0, Some(71)), 1000);
}
#[test]
fn speed_table_rejects_hysteresis_at_or_above_smallest_gap() {
    let mut table = raw();
    for h in [0, 35] {
        table.auto_hysteresis = h;
        assert!(SpeedTable::new(table, motor()).is_some());
    }
    for h in [36, 37, u16::MAX] {
        table.auto_hysteresis = h;
        assert!(SpeedTable::new(table, motor()).is_none());
    }
}
