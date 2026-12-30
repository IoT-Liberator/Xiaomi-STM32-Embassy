//! The same MIIO queries enter both application adapters in src/miio/mod.rs.
//! Slot metadata selection is covered in mcu/crates/link-service/tests/service91.rs.
#[path = "support/numeric_radio.rs"]
mod numeric_radio;
#[path = "support/radio.rs"]
mod radio;

use purifier_boards::{MB4, MB4A, RMB1};

#[test]
fn installed_version_is_readable_before_and_after_the_service_91_probe() {
    // Use independent input strings and expected bytes, including the CR.
    let build = option_env!("FIRMWARE_BUILD")
        .and_then(|hex| u32::from_str_radix(hex, 16).ok())
        .unwrap_or(0);
    let version = format!("91 5 0 \"{}+{build:08x}\"", env!("CARGO_PKG_VERSION"));
    let get = "get_properties 91 5";
    let expected = format!("result {version}\r");

    for model in radio::OLED {
        let mut host = radio::Radio::new(model);
        assert_eq!(host.request(get), expected);
        assert_eq!(host.get(1), "0 1");
        assert_eq!(host.request(get), expected);
    }
    for board in [&MB4, &MB4A, &RMB1] {
        let mut host = numeric_radio::Peer::new(board);
        host.ask(get, &version);
        host.ask("get_properties 91 1", "91 1 0 1");
        host.ask(get, &version);
    }
}

/// The wire advertises the 10:x settings, the layout owns their words,
/// and the motor profile supplies the calibrated drive envelope.
#[test]
fn registered_settings_have_a_matching_layout_and_motor_adapter() {
    use miio_device::profile::Dialect;
    use purifier_storage::layout::Layout;

    for model in product_inputs::Model::ALL {
        let product = purifier::product(model);
        let settings = Layout::new(model).has_v17_settings();
        assert_eq!(product.wire.dialect == Dialect::V17, settings, "{model:?}");
        assert_eq!(product.speeds.per_unit_calibration, settings, "{model:?}");
        if settings {
            let limits = purifier::motor(model)
                .limits
                .expect("calibrated drive envelope");
            let speeds = purifier_profiles::calibration::calibrated_speeds([
                300, 771, 1300, 1600, 1900, 2200,
            ])
            .unwrap();
            assert_eq!(speeds.sleep_rpm, limits.minimum.get());
            assert_eq!(speeds.auto_rpm[5], limits.maximum.get());
            assert_eq!(speeds.manual_rpm, Some([771, 1600, 1900]));
        }
    }
}
