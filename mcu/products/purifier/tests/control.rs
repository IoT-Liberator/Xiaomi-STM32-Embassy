//! Model-local curve calibration, air quality bands and settings contracts.
use purifier_core::{
    Controller, CurveReject, Mode, Reject, Request, Settings,
    panel::next_mode_for,
    profile::{AirSample, Rpm, SpeedProfile},
};
use purifier_profiles::Model;
use purifier_profiles::catalogue;

fn initial(mode: Mode) -> Settings {
    Settings {
        power: true,
        mode,
        favorite_level: 0,
        fan_level: 1,
        brightness: 2,
        buzzer: true,
        child_lock: false,
    }
}

#[test]
fn every_favorite_level_has_its_speed_and_air_volume_and_none_exists_beyond() {
    for target in purifier_profiles::Target::all() {
        let profile = target.product().motor;
        let s = initial(Mode::Favorite);
        let mut ctl = Controller::for_profile(s, profile, purifier_core::BRIGHTNESS_MAX).unwrap();
        for (i, &rpm) in profile.favorite_rpm.iter().enumerate() {
            let index = u8::try_from(i).unwrap();
            ctl.apply(Request::SetFavoriteLevel(index)).unwrap();
            assert_eq!(u32::from(ctl.fixed_demand().map_or(0, Rpm::get)), rpm);
            assert_eq!(profile.favorite_index(rpm), Some(index));
            let volume = profile.volume_at(3600, u16::try_from(rpm).unwrap());
            assert_eq!(volume, profile.cadr.map_or(0, |v| v[i]));
        }
        let invalid = u8::try_from(profile.favorite_rpm.len()).unwrap();
        let before = ctl.settings();
        assert_eq!(
            ctl.apply(Request::SetFavoriteLevel(invalid)),
            Err(Reject::OutOfRange)
        );
        assert_eq!(ctl.settings(), before);
        assert!(
            Controller::for_profile(
                Settings {
                    favorite_level: invalid,
                    ..s
                },
                profile,
                purifier_core::BRIGHTNESS_MAX
            )
            .is_none()
        );
        assert_eq!(profile.favorite_index(1), None);
        ctl.apply(Request::SetPower(false)).unwrap();
        assert_eq!(ctl.fixed_demand().map_or(0, Rpm::get), 0);
    }
    assert_eq!(catalogue::mb5::PRODUCT.motor.volume_at(3600, 2000), 400);
    assert_eq!(catalogue::vb4::PRODUCT.motor.volume_at(3600, 1650), 500);
    assert_eq!(catalogue::meb1::PRODUCT.motor.volume_at(3600, 470), 0);
}

#[test]
fn brightness_limits_are_preserved_on_restore_and_command() {
    use purifier_profiles::catalogue::{self, Ui};
    let brightness = |ui| match ui {
        Ui::Segmented { layout } => layout.intensity.maximum(),
        _ => panic!("expected segment display"),
    };
    for (profile, maximum, limit) in [
        (
            catalogue::mb3::PRODUCT.motor,
            purifier_profiles::wire::product(Model::Mb3.expect_buffered())
                .wire
                .controls
                .brightness_max,
            2,
        ),
        (
            catalogue::meb1::PRODUCT.motor,
            purifier_profiles::wire::product(Model::Meb1.expect_buffered())
                .wire
                .controls
                .brightness_max,
            2,
        ),
        (
            catalogue::mb5::PRODUCT.motor,
            purifier_profiles::wire::product(Model::Mb5.expect_buffered())
                .wire
                .controls
                .brightness_max,
            2,
        ),
        (
            catalogue::vb4::PRODUCT.motor,
            purifier_profiles::wire::product(Model::Vb4.expect_buffered())
                .wire
                .controls
                .brightness_max,
            2,
        ),
        (
            catalogue::za1::PRODUCT.motor,
            purifier_profiles::wire::product(Model::Za1.expect_buffered())
                .wire
                .controls
                .brightness_max,
            2,
        ),
        (
            catalogue::mb4::PRODUCT.motor,
            brightness(catalogue::mb4::PRODUCT.ui),
            8,
        ),
        (
            catalogue::mb4a::PRODUCT.motor,
            brightness(catalogue::mb4a::PRODUCT.ui),
            8,
        ),
        (
            catalogue::rmb1::PRODUCT.motor,
            brightness(catalogue::rmb1::PRODUCT.ui),
            2,
        ),
    ] {
        let settings = Settings {
            brightness: limit,
            ..Settings::FACTORY
        };
        let mut ctl = Controller::for_profile(settings, profile, maximum).unwrap();
        assert_eq!(ctl.settings(), settings);
        ctl.apply(Request::SetBrightness(0)).unwrap();
        ctl.apply(Request::SetBrightness(limit)).unwrap();
        assert_eq!(
            ctl.apply(Request::SetBrightness(limit + 1)),
            Err(Reject::OutOfRange)
        );
        assert_eq!(ctl.settings(), settings);
        assert!(
            Controller::for_profile(
                Settings {
                    brightness: limit + 1,
                    ..settings
                },
                profile,
                maximum
            )
            .is_none()
        );
    }
}

#[test]
fn profiles_without_manual_mode_skip_it_for_keys_and_reject_it_for_commands() {
    for profile in [
        catalogue::za1::PRODUCT.motor,
        catalogue::mb4::PRODUCT.motor,
        catalogue::rmb1::PRODUCT.motor,
    ] {
        let mut ctl =
            Controller::for_profile(initial(Mode::Sleep), profile, purifier_core::BRIGHTNESS_MAX)
                .unwrap();
        assert!(
            Controller::for_profile(
                initial(Mode::Manual),
                profile,
                purifier_core::BRIGHTNESS_MAX
            )
            .is_none()
        );
        assert_eq!(ctl.apply(Request::SetFanLevel(1)), Err(Reject::OutOfRange));
        assert_eq!(
            ctl.apply(Request::SetMode(Mode::Manual)),
            Err(Reject::OutOfRange)
        );
        assert_eq!(
            ctl.set_if_gen(0, Some(false), Some(Mode::Manual)),
            Err(CurveReject::Unsupported)
        );
        assert_eq!(ctl.mode_gen(), 0);
        for mode in [Mode::Favorite, Mode::Auto, Mode::Sleep] {
            let action = next_mode_for(&ctl);
            for req in action.requests() {
                ctl.apply(req).unwrap();
            }
            assert_eq!(ctl.settings().mode, mode);
        }
    }
}

// Independent nominal targets, rounded once in RPM.
const AUTO_TARGETS: [(&SpeedProfile, [u16; 6]); 7] = [
    (
        catalogue::mb3::PRODUCT.motor,
        [390, 1005, 1363, 1506, 1721, 2150],
    ),
    (
        catalogue::meb1::PRODUCT.motor,
        [470, 900, 1150, 1250, 1400, 1700],
    ),
    (
        catalogue::mb5::PRODUCT.motor,
        [450, 992, 1307, 1433, 1622, 2000],
    ),
    (
        catalogue::vb4::PRODUCT.motor,
        [490, 896, 1131, 1226, 1367, 1650],
    ),
    (
        catalogue::za1::PRODUCT.motor,
        [420, 1025, 1376, 1517, 1728, 2150],
    ),
    (
        catalogue::mb4::PRODUCT.motor,
        [388, 952, 1279, 1410, 1607, 2000],
    ),
    (
        catalogue::rmb1::PRODUCT.motor,
        [420, 936, 1236, 1356, 1536, 1896],
    ),
];

#[test]
fn the_common_auto_shape_uses_the_full_motor_range_without_changing_sleep() {
    use purifier_core::{CurveParams, CurveSet};
    for (profile, speeds) in AUTO_TARGETS {
        let mut ctl =
            Controller::for_profile(initial(Mode::Auto), profile, purifier_core::BRIGHTNESS_MAX)
                .unwrap();
        assert!(ctl.curve_active());
        assert_eq!(ctl.anchor_x(), [0, 20, 35, 55, 100, 150]);
        assert_eq!(ctl.anchor_y(), Some(speeds));
        assert_eq!(ctl.curve_anchors(CurveSet::Auto), ctl.anchor_y());
        assert_eq!(ctl.fixed_demand(), None);
        assert_eq!(
            ctl.curve_anchors(CurveSet::Sleep).unwrap()[0],
            profile.sleep_rpm
        );
        ctl.set_curve(CurveSet::Sleep, 1, CurveParams::AUTO_DEFAULT)
            .unwrap();
        assert_eq!(ctl.curve_anchors(CurveSet::Sleep), Some(profile.auto_rpm));
    }
}

#[test]
fn a_speed_in_rpm_is_exact_and_in_whole_hz_rounded_down() {
    assert_eq!(Rpm::new(390).unwrap().whole_hz(), 97);
    assert_eq!(Rpm::new(470).unwrap().get(), 470);
    assert_eq!(Rpm::new(0), None);
}

#[test]
fn coarse_floors_are_model_specific_and_include_each_upper_limit() {
    for (profile, floors) in AUTO_TARGETS {
        let ctl =
            Controller::for_profile(initial(Mode::Auto), profile, purifier_core::BRIGHTNESS_MAX)
                .unwrap();
        for (index, band) in [
            (1, 0),
            (8, 0),
            (9, 1),
            (16, 1),
            (17, 2),
            (24, 2),
            (25, 3),
            (32, 3),
            (33, 4),
            (41, 4),
            (42, 5),
            (100, 5),
        ] {
            let sample = AirSample {
                pm25: Some(0),
                coarse: Some(index),
            };
            assert_eq!(ctl.coarse_floor(sample), floors[band]);
            assert_eq!(
                purifier_core::profile::coarse_band(sample.coarse),
                Some(band)
            );
        }
        for coarse in [None, Some(0), Some(101)] {
            let sample = AirSample { pm25: None, coarse };
            assert_eq!(ctl.coarse_floor(sample), 0);
            assert_eq!(purifier_core::profile::coarse_band(sample.coarse), None);
        }
    }
    let sample = AirSample {
        pm25: None,
        coarse: Some(100),
    };
    for product in [
        purifier_profiles::wire::product(Model::Mb3.expect_buffered()),
        purifier_profiles::wire::product(Model::Mb5.expect_buffered()),
        purifier_profiles::wire::product(Model::Za1.expect_buffered()),
    ] {
        assert_eq!(product.reported_bands(sample), (None, None));
    }
    for product in [
        purifier_profiles::wire::product(Model::Meb1.expect_buffered()),
        purifier_profiles::wire::product(Model::Vb4.expect_buffered()),
    ] {
        assert_eq!(product.reported_bands(sample), (Some(5), None));
    }
}

#[test]
fn a_profile_with_a_table_of_another_length_or_without_speed_is_refused() {
    assert!(
        SpeedProfile {
            cadr: Some(&[1]),
            ..*catalogue::mb5::PRODUCT.motor
        }
        .speeds()
        .is_none()
    );
    assert!(
        SpeedProfile {
            favorite_rpm: &[0; 12],
            ..*catalogue::mb5::PRODUCT.motor
        }
        .speeds()
        .is_none()
    );
}
