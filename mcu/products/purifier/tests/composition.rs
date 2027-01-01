//! Synthetic product substitutions use the same types as the production catalogue.
//! None of these declarations registers a distributable product.
use appliance::{Evidence, Execution, Identity};
use purifier_core::{Controller, Mode, Settings};
use purifier_profiles::{
    Model, Target,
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

    static ACTIVE: purifier_profiles::wire::Product =
        TEST_PRODUCT.control(Model::Mb5.expect_buffered());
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
            assert_eq!(spec.ui, model.panel().artwork.map_or(Ui::None, Ui::Oled));
            assert_eq!(model.hardware().board().id, spec.board.id);
            assert!(control.motor.limits_for(spec.motor).is_some());
        }
    }
}

#[test]
fn an_upper_lid_is_backed_by_a_pin_and_interrupt() {
    use purifier_profiles::{Board, boards::Contacts, catalogue::rmb1};
    const EXTRA: Board = Board {
        contacts: Contacts {
            lid: vb4::PRODUCT.board.contacts.lid,
            ..rmb1::PRODUCT.board.contacts
        },
        ..*rmb1::PRODUCT.board
    };
    const MISSING: Board = Board {
        contacts: Contacts {
            lid: None,
            ..vb4::PRODUCT.board.contacts
        },
        ..*vb4::PRODUCT.board
    };
    assert!(rmb1::PRODUCT.check_bindings().is_ok());
    assert!(vb4::PRODUCT.check_bindings().is_ok());
    for candidate in [
        Product {
            board: &EXTRA,
            ..rmb1::PRODUCT
        },
        Product {
            board: &MISSING,
            ..vb4::PRODUCT
        },
    ] {
        assert!(
            candidate
                .check_bindings()
                .unwrap_err()
                .contains("upper lid")
        );
    }
}

#[test]
fn the_register_speaker_cannot_bind_a_note_sequencer() {
    use purifier_profiles::{
        Board, boards::Buzzer, catalogue::rmb1, outputs::OutputProfile, tone::SoundSet,
    };
    const SEQUENCED: Board = Board {
        buzzer: Buzzer::Sequenced,
        ..*rmb1::PRODUCT.board
    };
    let product = Product {
        board: &SEQUENCED,
        outputs: OutputProfile {
            sounds: SoundSet::Melody,
            ..rmb1::PRODUCT.outputs
        },
        ..rmb1::PRODUCT
    };
    assert!(product.check_bindings().unwrap_err().contains("speaker"));
}

#[test]
fn the_polled_adapter_requires_an_exclusive_controller_for_each_i2c_owner() {
    use purifier_profiles::{Board, boards::Routing, catalogue::rmb1};
    use purifier_profiles::{
        boards::segment_pins::{SegmentPins, StandardI2c},
        devices::{EEPROM, SHT4X, bind_i2c},
    };
    const ROUTES: SegmentPins = {
        let Routing::Segment(routes) = rmb1::PRODUCT.board.routing else {
            panic!()
        };
        *routes
    };
    const BUS: StandardI2c = StandardI2c {
        devices: &[bind_i2c(EEPROM, 0x50), bind_i2c(SHT4X, 0x44)],
        ..ROUTES.eeprom()
    };
    const PINS: SegmentPins = SegmentPins {
        i2c: &[BUS],
        ..ROUTES
    };
    const SHARED: Board = Board {
        routing: Routing::Segment(&PINS),
        buses: bus_config::Buses {
            i2c: &[BUS.bus()],
            ..rmb1::PRODUCT.board.buses
        },
        ..*rmb1::PRODUCT.board
    };
    let conflict = Product {
        board: &SHARED,
        ..rmb1::PRODUCT
    };
    assert_eq!(
        conflict.check_bindings(),
        Err(
            "each polled I2C controller needs one client; shared controllers require transaction arbitration"
        )
    );
}

#[test]
fn presentation_radio_and_drive_are_independent_consumers() {
    use purifier_profiles::{
        catalogue::{Artwork, SettingsMap, Storage, mb4},
        motor::Drive,
    };

    // Keep the full-record memory contract and the board's timer.
    // Substitute the direct-RPM map, then the pulse/feedback calibration.
    use purifier_profiles::numeric::{NumericProperties, RadioInfo, Session};
    const MAP: NumericProperties = NumericProperties {
        properties: mb4::protocol::PROFILE.properties,
        radio_id: "example.airpurifier.synth",
        ble: mb4::protocol::PROFILE.ble,
        poll_ms: mb4::protocol::PROFILE.poll_ms,
        radio_info: RadioInfo::Clock,
    };
    const NUMERIC: Product = Product {
        protocol: Protocol::Numeric(Session::Buffered(&MAP)),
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
    let nominal = mb3::PRODUCT.control(Model::Mb3.expect_buffered());
    let numeric = NUMERIC.control(Model::Mb3.expect_buffered());
    assert_eq!(numeric.wire.model, "example.airpurifier.synth");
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
        let projected = product.control(Model::Mb3.expect_buffered());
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

#[test]
fn reusing_a_radio_map_rebinds_only_the_active_speed_domains() {
    use purifier_profiles::catalogue::za1;
    let compact = Product {
        motor: za1::PRODUCT.motor,
        ..mb5::PRODUCT
    };
    let original = mb5::PRODUCT.control(Model::Mb5.expect_buffered());
    let alternative = compact.control(Model::Mb5.expect_buffered());
    assert!(original.wire.controls.manual_levels.is_some());
    assert_eq!(alternative.wire.controls.manual_levels, None);
    assert_eq!(
        alternative.wire.controls.favorite_rpm,
        original.wire.controls.favorite_rpm
    );
    assert_eq!(
        alternative.wire.controls.brightness_max,
        original.wire.controls.brightness_max
    );
    assert_eq!(alternative.motor, original.motor);
    assert_eq!(alternative.wire.model, original.wire.model);
    assert_eq!(alternative.panel, original.panel);
}

#[test]
fn removing_the_indicator_lamps_keeps_the_tone_and_filter_calibrations() {
    use purifier_profiles::outputs::OutputProfile;
    let original = &mb3::PRODUCT;
    let unlit = Product {
        outputs: OutputProfile {
            indicators: None,
            ..original.outputs
        },
        ..mb3::PRODUCT
    };
    assert!(original.outputs.indicators.is_some());
    assert!(unlit.outputs.indicators.is_none());
    assert_eq!(unlit.check_bindings(), Ok(()));
    assert_eq!(unlit.outputs.sounds, original.outputs.sounds);
    assert_eq!(unlit.filter_lifetime, original.filter_lifetime);
    assert_eq!(unlit.protocol.radio_id(), original.protocol.radio_id());
    assert_eq!(unlit.motor, original.motor);
}

#[test]
fn electrical_substitutions_report_the_specific_missing_output() {
    use purifier_profiles::{outputs::OutputProfile, tone::SoundSet};
    let missing_strike = Product {
        outputs: OutputProfile {
            sounds: SoundSet::StruckChime,
            ..mb3::PRODUCT.outputs
        },
        ..mb3::PRODUCT
    };
    assert!(
        missing_strike
            .check_bindings()
            .unwrap_err()
            .contains("strike")
    );
    let missing_stage = Product {
        treatment: meb1::PRODUCT.treatment,
        ..mb3::PRODUCT
    };
    assert!(missing_stage.check_bindings().unwrap_err().contains("UV"));
    let missing_lamps = Product {
        outputs: OutputProfile {
            indicators: meb1::PRODUCT.outputs.indicators,
            ..mb5::PRODUCT.outputs
        },
        ..mb5::PRODUCT
    };
    assert!(missing_lamps.check_bindings().unwrap_err().contains("PWM"));
}

#[test]
fn panel_gestures_require_the_physical_input_reader() {
    use purifier_profiles::catalogue::{Controls, Inputs, za1};

    let rejected = [
        (&mb5::PRODUCT, Controls::TouchAndRear, "rear GPIO"),
        (&mb3::PRODUCT, Controls::FourKeys, "CKS05T"),
        (&meb1::PRODUCT, Controls::ThreeKeys, "three scanned GPIO"),
        (&mb5::PRODUCT, Controls::SerialGestures, "gesture UART"),
        (&za1::PRODUCT, Controls::ThreeKeys, "three scanned GPIO"),
    ];
    for (product, controls, diagnostic) in rejected {
        // Removing the display cannot relax a requirement of the keys.
        let variant = Product {
            inputs: Inputs::Panel(controls),
            ui: Ui::None,
            ..*product
        };
        assert!(
            variant.check_bindings().unwrap_err().contains(diagnostic),
            "{} accepted unsuitable input wiring for {controls:?}",
            variant.identity.id
        );
    }

    // The two boards with three GPIO keys can use the same controls.
    let other_board = Product {
        board: vb4::PRODUCT.board,
        ..mb5::PRODUCT
    };
    assert_eq!(other_board.check_bindings(), Ok(()));
}

#[test]
fn the_input_driver_uses_the_declared_touch_route() {
    use bus_config::{I2cBus, I2cRoute};
    use purifier_profiles::{Board, devices};

    static RELOCATED_TOUCH: Board = Board {
        buses: bus_config::Buses {
            i2c: &[
                I2cBus::standard(3, &[devices::RFID]),
                I2cBus::standard(1, &[devices::SHT3X, devices::TOUCH, devices::EEPROM]),
            ],
            ..mb3::PRODUCT.board.buses
        },
        ..*mb3::PRODUCT.board
    };
    let relocated = Product {
        board: &RELOCATED_TOUCH,
        ..mb3::PRODUCT
    };
    assert_eq!(relocated.check_bindings(), Ok(()));
    assert_eq!(
        relocated.board.i2c_route(devices::TOUCH),
        Some(I2cRoute {
            instance: 1,
            address: 0x10
        }),
    );
    assert_eq!(
        relocated.board.i2c_route(devices::RFID),
        Some(I2cRoute {
            instance: 3,
            address: 0x28
        }),
    );

    static NO_TOUCH: Board = Board {
        buses: bus_config::Buses {
            i2c: &[
                I2cBus::standard(1, &[devices::EEPROM, devices::SHT3X]),
                I2cBus::standard(3, &[devices::RFID]),
            ],
            ..mb3::PRODUCT.board.buses
        },
        ..*mb3::PRODUCT.board
    };
    let absent_touch = Product {
        board: &NO_TOUCH,
        ..mb3::PRODUCT
    };
    assert!(absent_touch.check_bindings().unwrap_err().contains("IRQ"));

    static NO_SHARED_TOUCH: Board = Board {
        buses: bus_config::Buses {
            i2c: &[
                I2cBus::standard(1, &[devices::EEPROM, devices::RFID]),
                I2cBus::standard(3, &[devices::SHT4X, devices::GAS_PROBE]),
            ],
            ..meb1::PRODUCT.board.buses
        },
        ..*meb1::PRODUCT.board
    };
    let absent_shared_touch = Product {
        board: &NO_SHARED_TOUCH,
        ..meb1::PRODUCT
    };
    assert!(
        absent_shared_touch
            .check_bindings()
            .unwrap_err()
            .contains("CKS05T")
    );

    use purifier_profiles::catalogue::za1;
    static NO_GESTURES: Board = Board {
        buses: bus_config::Buses {
            // Merely finding a 9600-baud peripheral or a similarly named
            // device routed to a different UART cannot bind the decoder.
            serial: &[
                bus_config::UartPort::new(1, devices::PARTICLES),
                bus_config::UartPort::new(4, devices::GESTURES),
            ],
            ..za1::PRODUCT.board.buses
        },
        ..*za1::PRODUCT.board
    };
    let wrong_gesture_uart = Product {
        board: &NO_GESTURES,
        ..za1::PRODUCT
    };
    assert!(
        wrong_gesture_uart
            .check_bindings()
            .unwrap_err()
            .contains("gesture UART")
    );
}

#[test]
fn a_recovery_pulse_does_not_authorize_a_particle_duty_cycle() {
    use purifier_profiles::outputs::OutputProfile;
    let periodic = Product {
        outputs: OutputProfile {
            sensor: mb5::PRODUCT.outputs.sensor,
            ..mb3::PRODUCT.outputs
        },
        ..mb3::PRODUCT
    };
    assert!(
        periodic
            .check_bindings()
            .unwrap_err()
            .contains("duty cycle")
    );
    assert!(mb3::PRODUCT.check_bindings().is_ok());
    assert!(mb5::PRODUCT.check_bindings().is_ok());
}

#[test]
fn factory_radio_composes_with_a_buffered_product_and_full_records() {
    use purifier_profiles::{
        catalogue::{Storage, mb4, rmb1},
        numeric::Session,
    };

    for radio in [&mb4::protocol::PROFILE, &rmb1::protocol::PROFILE] {
        for drive in [mb3::PRODUCT.drive, mb4::PRODUCT.drive] {
            let product = Product {
                protocol: Protocol::Numeric(Session::Factory(radio)),
                drive,
                ..mb3::PRODUCT
            };
            assert_eq!(product.check_bindings(), Ok(()));
            assert!(matches!(product.storage, Storage::Records(_)));
            assert!(std::ptr::eq(product.board, mb3::PRODUCT.board));
            let control = product.control(Model::Mb3.expect_buffered());
            assert_eq!(control.wire.model, radio.radio_id);
            assert_eq!(
                control.motor,
                product
                    .resolve_resources()
                    .unwrap()
                    .buffered()
                    .unwrap()
                    .drive
            );
        }
    }

    for protocol in [
        mb3::PRODUCT.protocol,
        Protocol::Numeric(Session::Factory(&rmb1::protocol::PROFILE)),
    ] {
        let sparse = Product {
            protocol,
            storage: rmb1::PRODUCT.storage,
            ..mb3::PRODUCT
        };
        assert_eq!(sparse.check_bindings(), Ok(()));
        assert!(std::ptr::eq(sparse.board, mb3::PRODUCT.board));
    }
}

#[test]
fn registered_targets_narrow_to_only_the_fitted_adapter() {
    // Independent expectations for all fitted boards. These also catch a
    // declaration accidentally pointed at the other adapter's board.
    for model in [Model::Mb3, Model::Meb1, Model::Mb5, Model::Vb4, Model::Za1] {
        let target = model.target();
        assert_eq!(target.buffered().unwrap().model(), model);
        assert!(target.polled().is_none());
    }
    for model in [Model::Mb4, Model::Mb4a, Model::Rmb1] {
        let target = model.target();
        assert_eq!(target.polled().unwrap().model(), model);
        assert!(target.buffered().is_none());
    }
}

#[test]
fn feedback_requires_a_nonzero_edge_count_for_both_waveforms() {
    use purifier_profiles::motor::Drive;
    for mut product in [mb3::PRODUCT, meb1::PRODUCT] {
        assert_eq!(product.drive.pulses_per_rev(), 15);
        match &mut product.drive {
            Drive::Pulse(pulse) => pulse.pulses_per_rev = 0,
            Drive::Timer(timer) => timer.pulses_per_rev = 0,
        }
        assert_eq!(
            product.check_bindings(),
            Err("tachometer requires at least one edge per revolution"),
            "{}",
            product.identity.id
        );
    }
}

#[test]
fn reserved_uart_pads_have_a_direction_and_no_live_serial_consumer() {
    for (product, instance, tx, rx) in [
        (meb1::PRODUCT, 6, "PA11", "PA12"),
        (mb5::PRODUCT, 2, "PA2", "PA3"),
        (vb4::PRODUCT, 5, "PC12", "PD2"),
    ] {
        let routes = product.board.schematic().unwrap();
        assert_eq!(routes.pin("diagnostic_tx"), Some(tx));
        assert_eq!(routes.pin("diagnostic_rx"), Some(rx));
        assert!(routes.serial.iter().all(|port| port.instance != instance));
    }
}

#[test]
fn attaching_a_gas_sensor_requires_a_climate_sensor() {
    use purifier_profiles::{boards::Board, devices};
    static BOARD: Board = Board {
        buses: bus_config::Buses {
            i2c: &[
                bus_config::I2cBus::standard(1, &[devices::EEPROM, devices::RFID, devices::SGP30]),
                bus_config::I2cBus::standard(3, &[devices::TOUCH]),
            ],
            ..mb3::PRODUCT.board.buses
        },
        ..*mb3::PRODUCT.board
    };
    let product = Product {
        board: &BOARD,
        ..mb3::PRODUCT
    };
    assert_eq!(
        product.check_bindings(),
        Err("the gas acquisition task requires a temperature and humidity sensor")
    );
}

#[test]
fn the_gas_attachment_selects_its_route_and_probe_policy() {
    use purifier_profiles::{boards::Board, devices, sensors::GasPort};
    static BOARD: Board = Board {
        buses: bus_config::Buses {
            i2c: &[
                I2cBus::standard(
                    1,
                    &[
                        devices::EEPROM,
                        devices::SHT3X,
                        devices::RFID,
                        devices::GAS_PROBE,
                    ],
                ),
                I2cBus::standard(3, &[devices::TOUCH]),
            ],
            ..mb3::PRODUCT.board.buses
        },
        ..*mb3::PRODUCT.board
    };
    static TWO_GAS_ROLES: Board = Board {
        buses: bus_config::Buses {
            i2c: &[
                BOARD.buses.i2c[0],
                I2cBus::standard(3, &[devices::TOUCH, devices::SGP30]),
            ],
            ..BOARD.buses
        },
        ..BOARD
    };
    use bus_config::I2cBus;
    let product = Product {
        board: &BOARD,
        ..mb3::PRODUCT
    };
    assert_eq!(product.check_bindings(), Ok(()));
    let sensor = product.board.gas_sensor().unwrap().unwrap();
    assert_eq!(sensor.port, GasPort::Optional);
    assert_eq!((sensor.route.instance, sensor.route.address), (1, 0x58));
    assert_eq!(mb3::PRODUCT.board.gas_sensor(), Ok(None));
    let ambiguous = Product {
        board: &TWO_GAS_ROLES,
        ..product
    };
    assert_eq!(
        ambiguous.check_bindings(),
        Err("declare one SGP30 or optional gas probe")
    );
}

#[test]
fn the_chime_requires_its_physical_strike_line() {
    use purifier_profiles::{Board, boards::Schematic};
    const BASE: &Board = meb1::PRODUCT.board;
    const NO_STRIKE: Schematic = Schematic {
        reserved_pads: &[
            ("SWDIO", "PA13"),
            ("SWCLK", "PA14"),
            ("plasma", "PC11"),
            ("uv", "PB3"),
        ],
        ..BASE.schematic().unwrap()
    };
    const BOARD: Board = Board {
        routing: BASE.routing.with_schematic(&NO_STRIKE),
        ..*BASE
    };
    let product = Product {
        board: &BOARD,
        ..meb1::PRODUCT
    };
    assert!(product.check_bindings().unwrap_err().contains("strike"));
}

#[test]
fn three_i2c_controllers_exceed_buffered_adapter_capacity() {
    use purifier_profiles::boards::Board;
    static BOARD: Board = Board {
        buses: bus_config::Buses {
            i2c: &[
                mb3::PRODUCT.board.buses.i2c[0],
                bus_config::I2cBus::standard(2, &[]),
                mb3::PRODUCT.board.buses.i2c[1],
            ],
            ..mb3::PRODUCT.board.buses
        },
        ..*mb3::PRODUCT.board
    };
    let product = Product {
        board: &BOARD,
        ..mb3::PRODUCT
    };
    assert_eq!(
        product.check_bindings(),
        Err("the buffered adapter can own at most two I2C controllers")
    );
}
