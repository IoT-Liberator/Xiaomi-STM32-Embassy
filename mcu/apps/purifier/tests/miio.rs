//! The same MIIO queries enter both application adapters in src/miio/mod.rs.
//! A contradictory slot header is exercised in sim/cortexsim/tests/update/slot_flag.rs.
#[path = "support/numeric_radio.rs"]
mod numeric_radio;
#[path = "support/radio.rs"]
mod radio;
#[path = "miio/radio_update.rs"]
mod radio_update;
#[path = "miio/service91.rs"]
mod service91;

use purifier_boards::{MB4, MB4A, RMB1};

/// Private extensions keep one error vocabulary independent of the factory
/// property map. An H43 provides PM2.5 but none of the optional words.
#[test]
fn service_91_distinguishes_unassigned_missing_and_non_numeric_properties() {
    let queries = [
        ("get_properties 91 22 91 62", "91 22 -4001 91 62 -4001"),
        ("set_properties 91 22 0", "91 22 -4003"),
        ("get_properties 91 1", "91 1 0 1"),
        (
            "get_properties 91 10 91 11 91 12 91 15",
            "91 10 -4004 91 11 -4004 91 12 -4004 91 15 -4004",
        ),
        (
            "get_properties 91 16 91 17 91 60",
            "91 16 -4004 91 17 -4004 91 60 0 2",
        ),
        ("range_get 91 62 91 10 0", "91 62 -4004"),
        ("range_get 91 62 91 11 0", "91 62 -4004"),
        ("range_get 91 62 91 12 0", "91 62 -4004"),
        ("range_get 91 62 91 15 0", "91 62 -4004"),
        ("range_get 91 62 91 16 0", "91 62 -4003"),
        ("range_get 91 62 91 17 0", "91 62 -4003"),
        ("range_get 91 62 91 60 0", "91 62 -4003"),
        ("range_get 91 62 91 11 1", "91 62 -4003"),
        (
            "range_get 91 62 91 21 1",
            r#"91 62 0 "1,91,21,1,0,600,1,0""#,
        ),
    ];
    for model in radio::OLED {
        let mut host = radio::Radio::new(model);
        host.snap.pm25 = Some(12);
        host.snap.particles.kind = Some(0x43);
        for (command, expected) in queries {
            assert_eq!(
                host.request(command),
                format!("result {expected}\r"),
                "{model:?}: {command}"
            );
        }
    }
    for board in [&MB4, &MB4A, &RMB1] {
        let mut host = numeric_radio::Peer::new(board);
        for (command, expected) in queries {
            host.ask(command, expected);
        }
    }
}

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

/// A v17 radio needs storage for its words. Per-unit level calibration is
/// selected separately and must respect the registered motor's envelope.
#[test]
fn registered_settings_have_a_matching_layout_and_motor_adapter() {
    use miio_device::profile::Dialect;
    use purifier_storage::layout::{Layout, full_records::Cell};

    for model in product_inputs::BufferedModel::all() {
        let product = purifier::product(model);
        if product.wire.dialect == Dialect::V17 {
            let layout = Layout::for_model(model.model()).unwrap();
            assert!(
                layout.record_slot(Cell::FAVORITE_SPEED).is_some(),
                "{model:?}"
            );
            for i in 0..6 {
                assert!(
                    layout.record_slot(Cell::level_speed(i)).is_some(),
                    "{model:?} {i}"
                );
            }
        }
        if product.speeds.per_unit_calibration {
            let limits = purifier::motor(model)
                .limits_for(product.speeds)
                .expect("calibrated drive envelope");
            let speeds = product
                .calibrated_speeds([300, 771, 1300, 1600, 1900, 2200])
                .unwrap();
            let clamp = |rpm: u16| rpm.clamp(limits.minimum.get(), limits.maximum.get());
            assert_eq!(speeds.sleep_rpm, clamp(300));
            assert_eq!(speeds.auto_rpm[5], clamp(2200));
            assert_eq!(
                speeds.manual_rpm,
                product
                    .speeds
                    .manual_rpm
                    .map(|_| [771, 1600, 1900].map(clamp))
            );
        }
    }
}

#[test]
fn the_factory_fault_mapping_selects_whether_a_missing_tag_is_reported() {
    const MB5: purifier_profiles::BufferedModel = purifier_profiles::Model::Mb5.expect_buffered();
    const MEB1: purifier_profiles::BufferedModel = purifier_profiles::Model::Meb1.expect_buffered();
    const VB4: purifier_profiles::BufferedModel = purifier_profiles::Model::Vb4.expect_buffered();
    for (model, expected) in [(MEB1, 0), (MB5, 4), (VB4, 4)] {
        let mut host = radio::Radio::new(model);
        host.app.tag_missing();
        host.snap = host.app.control(1, 0, Default::default()).snapshot;
        assert_eq!(
            host.request("get_properties 2 2"),
            format!("result 2 2 0 {expected}\r"),
            "{model:?}"
        );
    }
}

#[test]
fn mapped_filter_adjustments_require_a_current_counter_even_with_a_known_uid() {
    const MB5: purifier_profiles::BufferedModel = purifier_profiles::Model::Mb5.expect_buffered();
    const MEB1: purifier_profiles::BufferedModel = purifier_profiles::Model::Meb1.expect_buffered();
    const VB4: purifier_profiles::BufferedModel = purifier_profiles::Model::Vb4.expect_buffered();
    const ZA1: purifier_profiles::BufferedModel = purifier_profiles::Model::Za1.expect_buffered();
    for (model, address) in [(MEB1, "10 1"), (MB5, "10 1"), (VB4, "10 1"), (ZA1, "9 2")] {
        let mut host = radio::Radio::new(model);
        host.app.tag_read([1; 7], 7200);
        host.snap = host.app.control(1, 0, Default::default()).snapshot;
        assert!(host.app.link().model_state.tag.is_some());
        host.request("get_properties 91 1");
        let probe = format!("range_get 91 62 {address} 1");
        let change = format!("set_properties {address} 1");
        assert_eq!(host.request(&probe), "result 91 62 -4004\r", "{model:?}");
        assert_eq!(host.request(&change), format!("result {address} -4004\r"));
        if matches!(model, MB5 | VB4) {
            assert_eq!(host.request("action 4 1"), "result 4 1 -4004\r");
        }
        assert_eq!(host.app.link().model_state.filter_set, None);
        host.snap.filter_tag = Some(link_service::FilterTag {
            uid: [1; 7],
            use_readable: true,
            pages: None,
        });
        assert!(host.request(&probe).starts_with("result 91 62 0 "));
        assert_eq!(host.request(&change), format!("result {address} 0\r"));
        assert_eq!(host.app.link().model_state.filter_set, Some(1));
    }
}

#[test]
fn headless_numeric_appliances_keep_control_without_display_properties() {
    use miot_session::{Properties, Value};
    use purifier_boards::BoardProfile;
    use purifier_profiles::storage::Preference;

    static DIRECT: BoardProfile = BoardProfile {
        brightness_max: None,
        ..MB4
    };
    static INDEXED: BoardProfile = BoardProfile {
        brightness_max: None,
        ..RMB1
    };

    for (board, display, mode_after_secondary) in [(&DIRECT, "7 2", 0), (&INDEXED, "13 2", 1)] {
        assert!(
            board.pins.panel.is_some(),
            "reuse a board without enabling its panel"
        );
        assert!(board.display_bus().is_none());
        let mut host = numeric_radio::Peer::new(board);
        assert!(host.unit.display().is_none());
        assert_eq!(host.unit.preference(Preference::Brightness), None);
        assert_eq!(host.unit.preference(Preference::TemperatureUnit), None);
        assert!(!host.unit.can_restore_preference(Preference::Brightness));
        assert!(
            !host
                .unit
                .can_restore_preference(Preference::TemperatureUnit)
        );
        assert!(!host.unit.apply_preference(Preference::Brightness, 0));
        assert!(!host.unit.apply_preference(Preference::TemperatureUnit, 1));
        host.ask(
            &format!("get_properties {display}"),
            &format!("{display} -4001"),
        );
        host.ask(
            &format!("set_properties {display} 0"),
            &format!("{display} -4003"),
        );
        host.ask("get_properties 7 1 14 1", "7 1 -4001 14 1 -4001");
        host.ask("set_properties 7 1 true 14 1 2", "7 1 -4003 14 1 -4003");
        host.ask("get_properties 91 1", "91 1 0 1");
        host.ask(&format!("range_get 91 62 {display} 1"), "91 62 -4003");
        host.ask("set_properties 91 21 2", "91 21 0");
        assert!(host.unit.take_identify_chirp());
        assert!(host.unit.display().is_none());
        host.ask("set_properties 2 4 0 2 1 true", "2 4 0 2 1 0");
        assert_ne!(host.advance(1_000), 0);
        // Brief secondary press used to wake a blank Lite display. Without
        // a display, the same sampled mode key advances immediately.
        host.unit.sample_keys(host.now, [false, true]);
        host.unit.sample_keys(host.now + 100, [false, false]);
        assert_eq!(
            host.unit.read_numeric(2, 4),
            Ok(Value::Int(mode_after_secondary))
        );
        host.unit.contact(true);
        assert_eq!(host.advance(100), 0);
        host.ask("get_properties 2 1", "2 1 0 false");
        assert!(host.unit.display().is_none());
    }
}
