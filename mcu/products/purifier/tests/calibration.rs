//! Synthetic combinations of settings, drive limits and panel capabilities.
use purifier_core::{
    motor::RpmLimits,
    profile::{Rpm, SpeedProfile},
};
use purifier_profiles::{
    Model, catalogue,
    motor::{self, MotorProfile},
    wire::Product,
};

#[test]
fn installing_six_levels_cannot_add_a_manual_mode() {
    static PROFILE: SpeedProfile = SpeedProfile {
        per_unit_calibration: true,
        ..*catalogue::za1::PRODUCT.motor
    };
    let active = Product {
        wire: purifier_profiles::wire::product(Model::Mb3.expect_buffered()).wire,
        speeds: &PROFILE,
        ..*purifier_profiles::wire::product(Model::Za1.expect_buffered())
    };
    let table = active
        .calibrated_speeds([420, 641, 1250, 1410, 1700, 2150])
        .unwrap();
    assert_eq!(table.manual_rpm, None);
}

#[test]
fn a_calibrated_motor_uses_its_own_limits_presets_and_delivery() {
    use purifier_core::{Controller, Mode, Request, Settings};
    // Synthetic v17 wire, 12-level drive and a wider panel brightness range.
    static SPEEDS: SpeedProfile = SpeedProfile {
        per_unit_calibration: true,
        ..*catalogue::mb5::PRODUCT.motor
    };
    let product = Product {
        wire: purifier_profiles::wire::product(Model::Mb3.expect_buffered()).wire,
        speeds: &SPEEDS,
        ..*purifier_profiles::wire::product(Model::Mb5.expect_buffered())
    };
    let levels = [300, 771, 1301, 1507, 1711, 2200];
    assert!(
        purifier_profiles::wire::product(Model::Mb5.expect_buffered())
            .calibrated_speeds(levels)
            .is_none()
    );
    let table = product.calibrated_speeds(levels).unwrap();
    assert_eq!(table.sleep_rpm, 450);
    assert_eq!(table.manual_rpm, Some([771, 1507, 1711]));
    assert_eq!(table.auto_rpm[5], 2000);
    assert_eq!(
        table.favorites(),
        catalogue::mb5::PRODUCT.motor.speeds().unwrap().favorites()
    );
    assert_eq!(product.speeds.volume_at(3600, table.favorites()[11]), 400);
    assert_eq!(product.bounded_favorite(300), Rpm::new(450));
    assert_eq!(product.bounded_favorite(1203), Rpm::new(1203));
    assert_eq!(product.bounded_favorite(2200), Rpm::new(2000));
    let initial = Settings {
        power: true,
        mode: Mode::Favorite,
        favorite_level: 3,
        fan_level: 1,
        brightness: 6,
        buzzer: false,
        child_lock: false,
    };
    let mut ctl = Controller::for_profile(
        initial,
        product.speeds,
        purifier_core::EXTENDED_BRIGHTNESS_MAX,
    )
    .unwrap();
    ctl.set_table(Some(table));
    assert_eq!(ctl.settings(), initial);
    assert_eq!(ctl.fixed_demand(), Rpm::new(1050));
    assert!(ctl.apply(Request::SetFavoriteLevel(12)).is_err());
    assert!(ctl.apply(Request::SetBrightness(8)).is_ok());
    assert!(ctl.apply(Request::SetBrightness(9)).is_err());
    assert!(
        product
            .calibrated_speeds([451, 771, 600, 1507, 1711, 2200])
            .is_none()
    );
    assert!(
        product
            .calibrated_speeds([0, 771, 1301, 1507, 1711, 2200])
            .is_none()
    );
}

#[test]
fn explicit_drive_limits_supersede_the_factory_range_without_replacing_the_table() {
    static SPEEDS: SpeedProfile = SpeedProfile {
        per_unit_calibration: true,
        ..*catalogue::meb1::PRODUCT.motor
    };
    let limits = RpmLimits::for_range(Rpm::new(511).unwrap(), Rpm::new(1643).unwrap());
    let active = |limits| Product {
        motor: MotorProfile {
            limits: Some(limits),
            ..motor::MEB1
        },
        wire: purifier_profiles::wire::product(Model::Mb3.expect_buffered()).wire,
        speeds: &SPEEDS,
        ..*purifier_profiles::wire::product(Model::Meb1.expect_buffered())
    };
    let levels = [305, 770, 1111, 1235, 1513, 2151];
    let product = active(limits);
    let table = product.calibrated_speeds(levels).unwrap();
    assert_eq!((table.sleep_rpm, table.auto_rpm[5]), (511, 1643));
    assert_eq!(
        table.favorites(),
        catalogue::meb1::PRODUCT.motor.speeds().unwrap().favorites()
    );
    assert_eq!(product.speeds.cadr, None);
    assert_eq!(product.bounded_favorite(2151), Rpm::new(1643));
    for bad in [
        RpmLimits {
            maximum: Rpm::new(390).unwrap(),
            ..limits
        },
        RpmLimits {
            stall_window_ms: 0,
            ..limits
        },
    ] {
        assert!(active(bad).calibrated_speeds(levels).is_none());
        assert!(active(bad).bounded_favorite(900).is_none());
    }
}
