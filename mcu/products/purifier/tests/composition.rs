//! Synthetic product substitutions use the same types as the production catalogue.
//! None of these declarations registers a distributable product.
use appliance::{Evidence, Execution, Identity};
use purifier_core::{Controller, Mode, Settings};
use purifier_profiles::{
    Target,
    catalogue::{Product, Protocol, Ui, mb3, mb5, meb1, vb4},
    memory::MemoryLayout,
};

const TEST_PRODUCT: Product = Product {
    identity: Identity {
        id: "fixture",
        name: "Test bench",
        model_number: Evidence::Unknown,
    },
    motor: meb1::PRODUCT.motor,
    protocol: Protocol::Properties(&vb4::protocol::PROFILE),
    ..mb5::PRODUCT
};

#[test]
fn replacing_a_radio_and_speed_table_does_not_change_the_board_or_loader() {
    let original = &mb5::PRODUCT;
    let test = &TEST_PRODUCT;
    assert!(std::ptr::eq(original.board, test.board));
    assert_eq!(original.loader, test.loader);
    assert_eq!(original.ui, test.ui);
    assert_eq!(original.execution, test.execution);
    assert_ne!(original.protocol.radio_id(), test.protocol.radio_id());
    assert_eq!(test.protocol.radio_id(), vb4::PRODUCT.protocol.radio_id());
    assert_eq!(
        test.motor.speeds().unwrap().auto_rpm,
        meb1::PRODUCT.motor.speeds().unwrap().auto_rpm
    );
    assert_ne!(test.motor.auto_rpm, original.motor.auto_rpm);
    assert!(
        Controller::for_profile(
            Settings {
                power: true,
                mode: Mode::Auto,
                ..Settings::FACTORY
            },
            test.motor,
            purifier_core::BRIGHTNESS_MAX
        )
        .is_some()
    );
    assert!(test.identity.id.parse::<Target>().is_err());
    assert_eq!(Target::selected(test.identity.id), None);
}

#[test]
fn the_selected_protocol_announces_itself_and_the_selected_table_drives_the_motor() {
    use miio_device::{Device, DeviceState};
    use purifier_core::Request;
    use purifier_profiles::Model;

    static ACTIVE: purifier_profiles::wire::Product = TEST_PRODUCT.control(Model::Mb5);
    let mut device = Device::with_profile(0, *b"0100", &ACTIVE.wire);
    let mut out = [0; 512];
    let mut announced = false;
    for ms in 0..6 {
        let n = device.poll_tx(ms, &DeviceState::default(), &mut out);
        if out[..n].starts_with(b"model ") {
            assert_eq!(&out[..n], b"model zhimi.airp.vb4\r");
            announced = true;
            break;
        }
        device.push(ms, b"ok\r");
    }
    assert!(announced);
    let mut ctl = Controller::for_profile(
        Settings::FACTORY,
        ACTIVE.speeds,
        purifier_core::BRIGHTNESS_MAX,
    )
    .unwrap();
    ctl.apply(Request::SetPower(true)).unwrap();
    ctl.apply(Request::SetMode(Mode::Manual)).unwrap();
    ctl.apply(Request::SetFanLevel(2)).unwrap();
    assert_eq!(ctl.fixed_demand().unwrap().get(), 1150);
    assert_eq!(mb5::PRODUCT.motor.manual_rpm.unwrap()[1], 1250);
}

#[test]
fn scheduling_is_not_inferred_from_the_panel_or_memory() {
    let fixture = Product {
        execution: Execution::Cooperative,
        ..mb3::PRODUCT
    };
    assert_eq!(fixture.check_bindings(), Ok(()));
    assert!(matches!(fixture.ui, Ui::Oled(_)));
    assert_ne!(fixture.execution, mb3::PRODUCT.execution);
    assert_eq!(fixture.motor.auto_rpm, mb3::PRODUCT.motor.auto_rpm);
    let resolve =
        |p: &Product| MemoryLayout::resolve(p.board.processor, p.loader, p.board.reservations);
    assert_eq!(resolve(&fixture), resolve(&mb3::PRODUCT));
}

#[test]
fn register_inputs_reject_missing_interrupt_wakes_before_linking() {
    use purifier_profiles::catalogue::rmb1;
    let unsupported = Product {
        execution: Execution::AsyncTasks,
        ..rmb1::PRODUCT
    };
    assert!(
        unsupported
            .check_bindings()
            .unwrap_err()
            .contains("wake source")
    );
    let wrong_board = Product {
        board: rmb1::PRODUCT.board,
        ..mb3::PRODUCT
    };
    assert!(
        wrong_board
            .check_bindings()
            .unwrap_err()
            .contains("wake source")
    );
}

#[test]
fn every_selector_agrees_with_its_declaration_and_control_projection() {
    for target in Target::all() {
        let spec = target.product();
        assert_eq!(spec.check_bindings(), Ok(()));
        assert_eq!(Target::selected(spec.identity.id), Some(target));
        assert_eq!(spec.identity.id.parse::<Target>(), Ok(target));
        assert!(!spec.protocol.radio_id().is_empty());
        assert!(spec.motor.speeds().is_some());
        if let Target::Buffered(model) = target {
            let control = purifier_profiles::wire::product(model);
            assert_eq!(control.model, model);
            assert_eq!(control.panel, spec.panel());
            assert_eq!(control.wire.model, spec.protocol.radio_id());
            assert_eq!(control.speeds, spec.motor);
            assert_eq!(spec.ui, Ui::Oled(model.panel().artwork.unwrap()));
            assert_eq!(model.hardware().board().id, spec.board.id);
            assert!(control.motor.limits_for(spec.motor).is_some());
        }
    }
}

#[test]
fn the_polled_adapter_requires_an_exclusive_controller_for_each_i2c_owner() {
    use purifier_profiles::{Board, boards::Routing, catalogue::rmb1};
    const PINS: purifier_profiles::boards::segment_pins::SegmentPins = {
        let Routing::Segment(routes) = rmb1::PRODUCT.board.routing else {
            panic!()
        };
        let mut pins = *routes;
        let mut sensor = pins.climate.unwrap();
        sensor.instance = pins.eeprom.peripheral.unwrap().0;
        pins.climate = Some(sensor);
        pins
    };
    const SHARED: Board = Board {
        routing: Routing::Segment(&PINS),
        ..*rmb1::PRODUCT.board
    };
    let conflict = Product {
        board: &SHARED,
        ..rmb1::PRODUCT
    };
    assert!(conflict.check_bindings().unwrap_err().contains("I2C"));
}

#[test]
fn presentation_radio_and_drive_are_independent_consumers() {
    use purifier_profiles::{
        Model,
        catalogue::{Artwork, SettingsMap, Storage, mb4},
        motor::Drive,
    };

    // Keep the full-record memory contract and the board's timer.
    // Substitute the direct-RPM map, then the pulse/feedback calibration.
    const NUMERIC: Product = Product {
        protocol: mb4::PRODUCT.protocol,
        ..mb3::PRODUCT
    };
    const PULSE: Product = Product {
        drive: mb4::PRODUCT.drive,
        ..NUMERIC
    };
    const ART: Product = Product {
        ui: Ui::Oled(Artwork::Elite),
        ..PULSE
    };
    const HEADLESS: Product = Product {
        ui: Ui::None,
        ..PULSE
    };
    let nominal = mb3::PRODUCT.control(Model::Mb3);
    let numeric = NUMERIC.control(Model::Mb3);
    assert_eq!(numeric.wire.model, "zhimi.airpurifier.mb4");
    assert_eq!(numeric.motor, nominal.motor);
    assert_eq!(numeric.panel, nominal.panel);
    assert_eq!(numeric.speeds, nominal.speeds);
    let Drive::Pulse(pulse) = mb4::PRODUCT.drive else {
        panic!("pulse fixture")
    };
    for product in [&PULSE, &ART, &HEADLESS] {
        assert_eq!(product.check_bindings(), Ok(()));
        assert!(matches!(
            product.storage,
            Storage::Records(SettingsMap::FullRecords)
        ));
        let projected = product.control(Model::Mb3);
        assert_eq!(projected.wire.model, numeric.wire.model);
        assert_eq!(projected.panel.controls, nominal.panel.controls);
        assert_eq!(projected.motor.limits, Some(*pulse.limits));
        assert_eq!(projected.motor.codec, nominal.motor.codec);
        assert_eq!(projected.motor.pulses_per_rev, pulse.pulses_per_rev);
        assert_eq!(product.loader, mb3::PRODUCT.loader);
        assert_eq!(projected.wire.display, !matches!(product.ui, Ui::None));
    }
    assert_eq!(ART.panel().artwork, Some(Artwork::Elite));
    assert_eq!(HEADLESS.panel().artwork, None);
}

#[test]
fn diagnostics_name_the_missing_peripheral_instead_of_the_product() {
    use purifier_profiles::catalogue::{mb4, rmb1};
    let missing_spi = Product {
        ui: mb3::PRODUCT.ui,
        ..mb4::PRODUCT
    };
    assert!(missing_spi.check_bindings().unwrap_err().contains("SPI"));
    let no_screen = Product {
        ui: Ui::None,
        ..rmb1::PRODUCT
    };
    assert_eq!(no_screen.check_bindings(), Ok(()));
    let narrow_counter = Product {
        drive: mb3::PRODUCT.drive,
        ..meb1::PRODUCT
    };
    assert!(
        narrow_counter
            .check_bindings()
            .unwrap_err()
            .contains("32-bit")
    );
    let incompatible_divider = Product {
        drive: meb1::PRODUCT.drive,
        ..mb4::PRODUCT
    };
    assert!(
        incompatible_divider
            .check_bindings()
            .unwrap_err()
            .contains("pulse drive")
    );
}
