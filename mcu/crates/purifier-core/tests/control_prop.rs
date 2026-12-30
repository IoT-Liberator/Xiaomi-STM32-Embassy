//! Settings requests, speed table validation and motor demand.
use proptest::prelude::*;
use purifier_core::{Controller, Mode, Reject, Request};
mod common;
use common::{profile, settings};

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
    Controller::new(settings(), profile().speeds())
}

#[test]
fn an_eight_level_motor_exposes_only_its_active_favorites() {
    let mut profile = profile();
    profile.favorite_rpm = &[400, 500, 600, 700, 800, 900, 1000, 1100];
    let speeds = profile
        .speeds()
        .expect("eight levels fit in the active table");
    assert_eq!(speeds.favorites().len(), 8);
    let mut ctl = Controller::new(settings(), Some(speeds));
    ctl.apply(Request::SetMode(Mode::Favorite)).unwrap();
    ctl.apply(Request::SetFavoriteLevel(7)).unwrap();
    assert_eq!(ctl.fixed_demand().unwrap().get(), 1100);
    assert_eq!(
        ctl.apply(Request::SetFavoriteLevel(8)),
        Err(Reject::OutOfRange)
    );
    assert_eq!(ctl.fixed_demand().unwrap().get(), 1100);
}

#[test]
fn favorite_storage_accepts_each_nonempty_length_without_truncating() {
    use purifier_core::FAVORITE_LEVELS;
    static LEVELS: [u32; FAVORITE_LEVELS + 1] = [800; FAVORITE_LEVELS + 1];
    let mut profile = profile();
    for count in 0..=LEVELS.len() {
        profile.favorite_rpm = &LEVELS[..count];
        assert_eq!(
            profile.speeds().map(|table| table.favorites().len()),
            (1..=FAVORITE_LEVELS).contains(&count).then_some(count)
        );
    }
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
        let table = present.then(|| profile().speeds().unwrap());
        let rpm = Controller::new(s, table)
            .fixed_demand()
            .map(purifier_core::profile::Rpm::get);
        prop_assert_eq!(
            rpm.is_some(), power && present && matches!(s.mode, Mode::Manual | Mode::Favorite)
        );
        if let Some(rpm) = rpm {
            match s.mode {
                Mode::Manual => prop_assert!([600, 1000, 1600].contains(&rpm)),
                _ => prop_assert!((400..=2400).contains(&rpm)),
            }
        }
    }

    #[test]
    fn a_higher_favorite_level_is_never_slower(a in 0u8..=14, b in 0u8..=14) {
        let mut ctl = controller();
        ctl.apply(Request::SetMode(Mode::Favorite)).unwrap();
        let mut rpm = |level| {
            ctl.apply(Request::SetFavoriteLevel(level)).unwrap();
            ctl.fixed_demand().unwrap().get()
        };
        prop_assert!(rpm(a.min(b)) <= rpm(a.max(b)));
        prop_assert_eq!((rpm(0), rpm(14)), (400, 2400));
    }

    #[test]
    fn a_speed_table_that_breaks_one_rule_is_refused(rule in 0usize..7) {
        let mut table = profile();
        match rule {
            0 => table.manual_rpm = Some([0, 1000, 1600]),
            1 => table.sleep_rpm = 0,
            2 => table.favorite_rpm = &[0],
            3 => table.favorite_rpm = &[600, 500, 700, 800, 900, 1000, 1100, 1200, 1300, 1400, 1500, 1600],
            4 => table.auto_rpm[0] = 0,
            5 => table.manual_rpm = Some([600, 500, 1600]),
            _ => table.auto_rpm[1] = 599,
        }
        prop_assert!(table.speeds().is_none());
        prop_assert!(profile().speeds().is_some());
    }
}
