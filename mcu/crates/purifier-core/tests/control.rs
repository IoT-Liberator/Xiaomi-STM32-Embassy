//! Control demand and validation tests.
use purifier_core::{Controller, Mode, Reject, Request, Settings};

mod common;
use common::{profile, settings};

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
    let mut ctl = Controller::new(settings(), profile().speeds());
    assert!(ctl.curve_ready());
    assert_eq!(ctl.fixed_demand(), None);
    let before = ctl.settings();
    assert_eq!(ctl.apply(Request::SetFanLevel(9)), Err(Reject::OutOfRange));
    assert_eq!(ctl.settings(), before);
    assert_eq!(ctl.apply(Request::SetMode(Mode::Favorite)), Ok(true));
    assert_eq!(ctl.apply(Request::SetMode(Mode::Favorite)), Ok(false));
    assert_eq!(
        ctl.fixed_demand()
            .map_or(0, purifier_core::profile::Rpm::get),
        400
    );
    assert_eq!(ctl.apply(Request::SetFavoriteLevel(14)), Ok(true));
    assert_eq!(
        ctl.fixed_demand()
            .map_or(0, purifier_core::profile::Rpm::get),
        2400
    );
    assert_eq!(ctl.apply(Request::SetPower(false)), Ok(true));
    assert_eq!(
        ctl.fixed_demand()
            .map_or(0, purifier_core::profile::Rpm::get),
        0
    );
    assert_eq!(
        Controller::new(settings(), None)
            .fixed_demand()
            .map_or(0, purifier_core::profile::Rpm::get),
        0
    );
}
#[test]
fn a_new_table_or_favorite_speed_takes_effect_at_once() {
    use purifier_core::{CurveSet, profile::Rpm};
    let mut ctl = Controller::new(settings(), None);
    assert!(!ctl.curve_ready());
    ctl.set_table(profile().speeds());
    assert_eq!(ctl.curve_anchors(CurveSet::Sleep).unwrap()[0], 400);
    let mut slower = profile();
    slower.sleep_rpm = 300;
    slower.auto_rpm[5] = 2600;
    ctl.set_table(slower.speeds());
    assert_eq!(ctl.curve_anchors(CurveSet::Sleep).unwrap()[0], 300);
    assert_eq!(ctl.anchor_y().unwrap()[5], 2600);
    assert_eq!(ctl.apply(Request::SetMode(Mode::Favorite)), Ok(true));
    assert_eq!(ctl.fixed_demand().map(Rpm::get), Some(400));
    ctl.set_calibrated_favorite(Rpm::new(1235));
    assert_eq!(ctl.fixed_demand().map(Rpm::get), Some(1235));
    ctl.set_calibrated_favorite(None);
    assert_eq!(ctl.fixed_demand().map(Rpm::get), Some(400));
    ctl.set_table(None);
    assert_eq!(ctl.fixed_demand(), None);
    assert!(!ctl.curve_ready());
}

#[test]
fn calibrated_levels_stay_ordered_and_within_the_drive_envelope() {
    use purifier_core::profile::Rpm;
    let table = profile().speeds().unwrap();
    let minimum = Rpm::new(388).unwrap();
    let maximum = Rpm::new(2200).unwrap();
    let calibrate = |levels| table.with_calibrated_levels(levels, minimum, maximum);

    let calibrated = calibrate([300, 771, 1301, 1603, 1901, 2300]).unwrap();
    assert_eq!(calibrated.sleep_rpm, 388);
    assert_eq!(calibrated.manual_rpm, Some([771, 1603, 1901]));
    assert_eq!(calibrated.auto_rpm[5], 2200);
    assert_eq!(calibrated.favorites(), table.favorites());
    assert!(calibrate([300, 771, 770, 1603, 1901, 2300]).is_none());
    assert!(calibrate([0, 771, 1301, 1603, 1901, 2300]).is_none());
    assert!(
        table
            .with_calibrated_levels([400; 6], maximum, minimum)
            .is_none()
    );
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
fn a_restored_favorite_is_not_a_command_to_rewrite_its_raw_calibration() {
    let mut ctl = Controller::new(settings(), profile().speeds());
    assert!(!ctl.restore_untouched(settings()));
    assert!(ctl.untouched(purifier_core::Setting::Favorite));
    assert_eq!(ctl.apply(Request::SetFavoriteLevel(0)), Ok(false));
    assert!(!ctl.untouched(purifier_core::Setting::Favorite));
}

#[test]
fn the_startup_read_respects_accepted_requests_even_if_idempotent() {
    let mut ctl = Controller::new(settings(), profile().speeds());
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
