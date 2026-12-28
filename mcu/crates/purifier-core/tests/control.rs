//! Control demand and validation tests.
use purifier_core::{Controller, Mode, Reject, Request, Settings, SpeedTable};

mod common;
use common::{motor, raw, settings};

#[test]
fn factory_settings_start_off_with_the_standard_controls() {
    assert_eq!(
        Settings::FACTORY,
        Settings {
            power: false,
            ..settings()
        }
    );
}

#[test]
fn fixed_modes_use_calibrated_speed_and_a_bad_request_changes_nothing() {
    let mut ctl = Controller::new(settings(), SpeedTable::new(raw(), motor()));
    assert!(ctl.curve_ready());
    assert_eq!(ctl.fixed_demand(), None);
    let before = ctl.settings();
    assert_eq!(ctl.apply(Request::SetFanLevel(9)), Err(Reject::OutOfRange));
    assert_eq!(ctl.settings(), before);
    assert_eq!(ctl.apply(Request::SetMode(Mode::Favorite)), Ok(true));
    assert_eq!(ctl.apply(Request::SetMode(Mode::Favorite)), Ok(false));
    assert_eq!(
        ctl.fixed_demand()
            .map_or(0, purifier_core::profile::Rpm::whole_hz),
        400
    );
    assert_eq!(ctl.apply(Request::SetFavoriteLevel(14)), Ok(true));
    assert_eq!(
        ctl.fixed_demand()
            .map_or(0, purifier_core::profile::Rpm::whole_hz),
        2400
    );
    assert_eq!(ctl.apply(Request::SetPower(false)), Ok(true));
    assert_eq!(
        ctl.fixed_demand()
            .map_or(0, purifier_core::profile::Rpm::whole_hz),
        0
    );
    assert_eq!(
        Controller::new(settings(), None)
            .fixed_demand()
            .map_or(0, purifier_core::profile::Rpm::whole_hz),
        0
    );
}
#[test]
fn a_new_table_or_favorite_speed_takes_effect_at_once() {
    use purifier_core::{CurveSet, profile::Rpm};
    let mut ctl = Controller::new(settings(), None);
    assert!(!ctl.curve_ready());
    ctl.set_table(SpeedTable::new(raw(), motor()));
    assert_eq!(ctl.curve_anchors(CurveSet::Sleep).unwrap()[0], 400);
    let mut slower = raw();
    slower.sleep_hz = 300;
    slower.auto_hz[5] = 2600;
    ctl.set_table(SpeedTable::new(slower, motor()));
    assert_eq!(ctl.curve_anchors(CurveSet::Sleep).unwrap()[0], 300);
    assert_eq!(ctl.anchor_y().unwrap()[5], 2600);
    assert_eq!(ctl.apply(Request::SetMode(Mode::Favorite)), Ok(true));
    assert_eq!(ctl.fixed_demand().map(Rpm::whole_hz), Some(400));
    ctl.set_favorite_hz(Some(1234));
    assert_eq!(ctl.fixed_demand().map(Rpm::whole_hz), Some(1234));
    ctl.set_favorite_hz(None);
    assert_eq!(ctl.fixed_demand().map(Rpm::whole_hz), Some(400));
    ctl.set_table(None);
    assert_eq!(ctl.fixed_demand(), None);
    assert!(!ctl.curve_ready());
}

#[test]
fn tables_out_of_order_or_with_a_speed_of_0_are_refused() {
    let mut table = raw();
    table.manual_hz = [1, 2, 1];
    assert!(SpeedTable::new(table, motor()).is_none());
    let mut table = raw();
    table.indicator_limits[0] = 0;
    assert!(SpeedTable::new(table, motor()).is_none());
    let mut table = raw();
    table.sleep_hz = 0;
    assert!(SpeedTable::new(table, motor()).is_none());
}

#[test]
fn every_speed_of_a_table_must_fit_the_motor_limits() {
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
                t.auto_hz.iter_mut().take(index + 1).for_each(|v| *v = hz);
            } else {
                t.auto_hz.iter_mut().skip(index).for_each(|v| *v = hz);
            }
            assert!(SpeedTable::new(t, motor()).is_none());
        }
        let mut t = raw();
        t.sleep_hz = hz;
        assert!(SpeedTable::new(t, motor()).is_none());
        let mut t = raw();
        t.auto_hz = [hz; 6];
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
fn the_sensor_counts_as_silent_exactly_at_the_limit_and_recovers() {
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

#[test]
fn the_startup_read_respects_accepted_requests_even_if_idempotent() {
    let mut ctl = Controller::new(settings(), SpeedTable::new(raw(), motor()));
    let saved = Settings {
        power: false,
        mode: Mode::Sleep,
        favorite_level: 5,
        fan_level: 3,
        brightness: 0,
        buzzer: false,
        child_lock: true,
    };
    assert_eq!(
        ctl.apply(Request::SetBrightness(3)),
        Err(Reject::OutOfRange)
    );
    assert_eq!(ctl.apply(Request::SetFavoriteLevel(0)), Ok(false));
    assert_eq!(ctl.set_if_gen(0, Some(true), None), Ok(false));
    assert_eq!(ctl.apply(Request::SetBuzzer(true)), Ok(false));
    assert!(ctl.restore_untouched(saved));
    assert_eq!(
        ctl.settings(),
        Settings {
            power: true,
            favorite_level: 0,
            buzzer: true,
            ..saved
        }
    );
}
