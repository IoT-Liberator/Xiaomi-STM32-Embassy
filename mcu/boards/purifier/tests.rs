//! Electrical declarations and cross-component substitution tests.
use super::*;

#[test]
fn ac_m6_b01_i2c_declaration_projects_both_buses() {
    let routes = AC_M6_B01.schematic().unwrap();
    assert_eq!(
        routes.i2c,
        &[
            I2cConnection {
                instance: 1,
                scl: "PB6",
                sda: "PB7",
                mode: "standard",
                slew: "Medium",
                internal_pullups: true,
                controls: &[I2cSignal {
                    address: 0x28,
                    signal: "reset",
                    pin: "PB8",
                }],
            },
            I2cConnection {
                instance: 3,
                scl: "PA8",
                sda: "PC9",
                mode: "standard",
                slew: "Medium",
                internal_pullups: true,
                controls: &[I2cSignal {
                    address: 0x10,
                    signal: "IRQ",
                    pin: "PC7",
                }],
            },
        ],
    );
    assert_eq!(routes.pin("rfid_rst"), Some("PB8"));
    assert_eq!(routes.pin("key"), Some("PC7"));
    let [storage, touch] = AC_M6_B01.buses.i2c else {
        panic!("AC-M6-B01 must expose both wired I2C controllers");
    };
    assert_eq!((storage.instance, storage.hz()), (1, 100_000));
    assert_eq!((touch.instance, touch.hz()), (3, 100_000));
    fn participants(bus: &bus_config::I2cBus) -> impl Iterator<Item = (&'static str, u8)> {
        bus.devices
            .iter()
            .map(|device| (device.role.key(), device.address))
    }
    assert!(participants(storage).eq([("eeprom", 0x50), ("sht3x", 0x44), ("rfid", 0x28)]));
    assert!(participants(touch).eq([("touch", 0x10)]));
}

#[test]
fn installation_supplies_the_address_without_changing_the_device_role() {
    use crate::devices::{EEPROM, RFID, SHT3X, TOUCH};
    use bus_config::{I2cBus, I2cDevice};

    const STORAGE: I2cDevice = I2cDevice {
        name: "alternate EEPROM label",
        address: 0x51,
        ..EEPROM
    };
    const CONTROLLER: I2cDevice = I2cDevice {
        name: "alternate touch label",
        address: 0x11,
        ..TOUCH
    };
    const BUSES: &[I2cBus] = &[
        I2cBus::standard(3, &[RFID, CONTROLLER]),
        I2cBus::standard(1, &[SHT3X, STORAGE]),
    ];
    let alternate = Board {
        buses: Buses {
            i2c: BUSES,
            ..AC_M6_B01.buses
        },
        ..AC_M6_B01
    };
    assert_eq!(alternate.check_i2c_roles(), Ok(()));
    assert_eq!(
        alternate.i2c_route(RFID),
        Some(bus_config::I2cRoute {
            instance: 3,
            address: 0x28
        })
    );
    assert_eq!(
        AC_M6_B01.i2c_route(RFID),
        Some(bus_config::I2cRoute {
            instance: 1,
            address: 0x28
        })
    );
    assert_eq!(alternate.i2c_address(EEPROM), Some(0x51));
    assert_eq!(alternate.i2c_address(TOUCH), Some(0x11));
    assert_eq!(AC_M6_B01.i2c_address(EEPROM), Some(0x50));
    assert_eq!(AC_M6_B01.i2c_address(TOUCH), Some(0x10));
    assert_eq!(MEB1_BOARD.i2c_address(crate::devices::CKS05T), Some(0x15));
}

#[test]
fn climate_population_changes_when_only_the_attachments_change() {
    use crate::devices::{EEPROM, RFID, TOUCH};
    use bus_config::I2cBus;

    static NO_CLIMATE: Board = Board {
        buses: Buses {
            i2c: &[
                I2cBus::standard(1, &[EEPROM, RFID]),
                I2cBus::standard(3, &[TOUCH]),
            ],
            ..AC_M6_B01.buses
        },
        ..AC_M6_B01
    };
    assert_eq!(NO_CLIMATE.climate_sensor(), None);
    let product = crate::Product {
        board: &NO_CLIMATE,
        ..*crate::Model::Mb3.product()
    };
    assert_eq!(product.check_bindings(), Ok(()));
}

const SINGLE_SHOT_BUSES: Buses = {
    use crate::devices::{EEPROM, RFID, SHT4X, TOUCH};
    use bus_config::I2cBus;
    Buses {
        i2c: &[
            I2cBus::standard(1, &[EEPROM, RFID]),
            I2cBus::standard(3, &[TOUCH, SHT4X]),
        ],
        ..AC_M6_B01.buses
    }
};

#[test]
fn replacement_sht4x_requires_its_own_measurement_policy() {
    const MISSING_POLICY: Board = Board {
        buses: SINGLE_SHOT_BUSES,
        ..AC_M6_B01
    };
    assert_eq!(
        MISSING_POLICY.check_i2c_roles(),
        Err("SHT4x attachment and measurement policy must be declared together"),
    );
}

#[test]
fn climate_driver_and_address_follow_the_replacement() {
    use crate::sensors::Sht4xAcquisition;
    const ACQUISITION: Sht4xAcquisition = Sht4xAcquisition {
        wait: drv_sht4x::Wait::Ms20,
        all_ones: drv_sht4x::AllOnes::Accept,
    };
    use bus_config::I2cRoute;

    const WIRING: Schematic = {
        let mut wiring = AC_M6_B01.schematic().unwrap();
        wiring.components.measurement = Some(ACQUISITION);
        wiring
    };
    static REPLACEMENT: Board = Board {
        buses: SINGLE_SHOT_BUSES,
        routing: AC_M6_B01.routing.with_schematic(&WIRING),
        ..AC_M6_B01
    };
    assert_eq!(
        REPLACEMENT.climate_sensor(),
        Some(ClimateSensor::Sht4x {
            route: I2cRoute {
                instance: 3,
                address: 0x44,
            },
            acquisition: ACQUISITION,
        }),
    );
    let product = crate::Product {
        board: &REPLACEMENT,
        sht4x_publication: Some(drv_sht4x::Publication::WholePercent),
        ..*crate::Model::Mb3.product()
    };
    assert_eq!(product.check_bindings(), Ok(()));
}

#[test]
fn ambiguous_role_has_a_physical_binding_diagnostic() {
    use crate::devices::{EEPROM, RFID};
    use bus_config::I2cBus;

    const SOURCE: &crate::Product = crate::Model::Mb3.product();
    static WIRING: Board = Board {
        buses: Buses {
            i2c: &[
                I2cBus::standard(1, &[EEPROM]),
                I2cBus::standard(
                    3,
                    &[
                        RFID,
                        bus_config::I2cDevice {
                            name: "same role on another bus",
                            address: 0x51,
                            ..EEPROM
                        },
                    ],
                ),
            ],
            ..SOURCE.board.buses
        },
        ..*SOURCE.board
    };
    let product = crate::Product {
        board: &WIRING,
        ..*SOURCE
    };
    assert_eq!(
        product.check_bindings(),
        Err("ambiguous I2C device role: declare the role once per board"),
    );
}

#[test]
fn rejects_address_collision_on_one_controller() {
    use crate::devices::{EEPROM, RFID, SHT3X, TOUCH};
    use bus_config::I2cBus;

    const PRODUCT: &crate::Product = crate::Model::Mb3.product();
    static BOARD: Board = Board {
        buses: Buses {
            i2c: &[
                I2cBus::standard(
                    1,
                    &[
                        EEPROM,
                        SHT3X,
                        bus_config::I2cDevice {
                            address: EEPROM.address,
                            ..RFID
                        },
                    ],
                ),
                I2cBus::standard(3, &[TOUCH]),
            ],
            ..AC_M6_B01.buses
        },
        ..AC_M6_B01
    };
    let product = crate::Product {
        board: &BOARD,
        ..*PRODUCT
    };
    assert_eq!(
        product.check_bindings(),
        Err("two I2C devices use the same address on one controller"),
    );
}

#[test]
fn rejects_controller_without_hal_pins() {
    use crate::devices::{EEPROM, RFID, SHT3X, TOUCH};
    use bus_config::I2cBus;

    static BOARD: Board = Board {
        buses: Buses {
            i2c: &[
                I2cBus::standard(1, &[EEPROM, SHT3X]),
                I2cBus::standard(2, &[RFID, TOUCH]),
            ],
            ..AC_M6_B01.buses
        },
        ..AC_M6_B01
    };
    assert_eq!(
        BOARD.check_i2c_roles(),
        Err("declared I2C controller is unavailable in the HAL pin routing"),
    );
}

#[test]
fn direct_period_width_depends_on_both_the_processor_and_the_wired_timer() {
    assert!(AC_M6_B01.supports_direct_32bit_period());
    for board in [
        MEB1_BOARD,
        MB5_BOARD,
        AC_M15_SC_B01,
        ZA1_BOARD,
        MB4_BOARD,
        MB4A_BOARD,
        RMB1_BOARD,
    ] {
        assert!(!board.supports_direct_32bit_period(), "{}", board.id);
    }
    let other_timer = Board {
        motor_timer: MEB1_BOARD.motor_timer,
        ..AC_M6_B01
    };
    assert!(!other_timer.supports_direct_32bit_period());
    // GD32 TIM2 is 16-bit. The same timer number on the F412 is 32-bit.
    let other_processor = Board {
        processor: AC_M6_B01.processor,
        ..MB5_BOARD
    };
    assert!(other_processor.supports_direct_32bit_period());
}

#[test]
fn the_sensor_control_pad_owns_its_minimum_pulse_and_startup_order() {
    for (board, recovery_ms, after_i2c) in [
        (AC_M6_B01, Some(1001), true),
        (MEB1_BOARD, None, false),
        (MB5_BOARD, Some(1101), false),
        (AC_M15_SC_B01, Some(1101), false),
        (ZA1_BOARD, None, false),
    ] {
        let routes = board.schematic().unwrap();
        assert_eq!(routes.sensor_after_i2c, after_i2c, "{}", board.key);
        assert_eq!(
            board.particle_control.recovery_ms(),
            recovery_ms,
            "{}",
            board.key
        );
    }
    for board in [MB4_BOARD, MB4A_BOARD, RMB1_BOARD] {
        assert_eq!(board.particle_control, ParticleControl::Fixed);
        assert_eq!(board.particle_control.recovery_ms(), None);
    }
}

#[test]
fn the_primary_interrupt_and_gpio_resistors_follow_the_fitted_inputs() {
    for (board, pin, line, pull, other) in [
        (AC_M6_B01, "PC7", KeyLine::DedicatedRising, "None", &[][..]),
        (MEB1_BOARD, "PA10", KeyLine::SharedFalling, "None", &[]),
        (MB5_BOARD, "PB10", KeyLine::ActiveLow, "Up", &["Up", "Up"]),
        (
            AC_M15_SC_B01,
            "PB7",
            KeyLine::ActiveLow,
            "Up",
            &["Up", "Up"],
        ),
        (ZA1_BOARD, "PC7", KeyLine::ActiveHigh, "None", &["None"]),
    ] {
        let wiring = board.schematic().unwrap();
        assert_eq!(wiring.pin("key"), Some(pin), "{}", board.key);
        assert_eq!(wiring.key_line, line);
        assert_eq!(wiring.key_pull, pull);
        assert_eq!(wiring.auxiliary_pulls, other);
    }
}

#[test]
fn fitted_indicator_roles_preserve_the_brightness_and_disabled_channels() {
    extern crate std;
    fn lamps(board: Board) -> std::vec::Vec<(&'static str, Option<usize>)> {
        board
            .indicators
            .iter()
            .flat_map(|bank| bank.outputs)
            .map(|output| (output.pin, output.lamp))
            .collect()
    }
    assert_eq!(
        lamps(AC_M6_B01),
        [("PA6", Some(0)), ("PA7", Some(1)), ("PB0", Some(2))]
    );
    assert_eq!(
        lamps(MEB1_BOARD),
        [
            ("PA9", Some(0)),
            ("PC7", Some(1)),
            ("PC8", Some(2)),
            ("PA15", Some(3)),
            ("PB10", Some(4))
        ]
    );
    assert_eq!(
        lamps(MB5_BOARD),
        [("PA6", Some(0)), ("PA7", None), ("PB0", Some(1))]
    );
    assert_eq!(
        lamps(AC_M15_SC_B01),
        [("PA9", None), ("PA10", Some(0)), ("PA11", Some(1))]
    );
    assert_eq!(
        lamps(ZA1_BOARD),
        [
            ("PA6", Some(0)),
            ("PA7", Some(1)),
            ("PB0", Some(2)),
            ("PB1", Some(3))
        ]
    );
}
