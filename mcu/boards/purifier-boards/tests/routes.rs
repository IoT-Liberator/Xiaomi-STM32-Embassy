//! Register and pin assignments expected independently of profile construction.

use purifier_boards::KeyLayout;
use purifier_boards::{
    Pin::{Pa, Pb, Pf},
    fixtures::{MB4, MB4A, RMB1},
};
use purifier_profiles::numeric::PropertyLayout;

#[test]
fn button_labels_identify_the_pads_without_changing_gestures() {
    use KeyLabel::{Brightness, Mode, Power, PowerMode};
    use purifier_profiles::{
        boards::{Board, MB4_BOARD, Routing, segment_pins::KeyLabel},
        catalogue::mb4,
    };

    for (board, expected) in [
        (MB4, [(Pb(14), PowerMode), (Pb(13), Brightness)]),
        (MB4A, [(Pb(13), Power), (Pb(14), Mode)]),
        (RMB1, [(Pb(14), Power), (Pb(15), Mode)]),
    ] {
        let pins = board.pins;
        assert_eq!(
            [0, 1].map(|index| (pins.keys[index], pins.key_labels[index])),
            expected
        );
    }

    // A replacement legend by itself cannot change key scanning or timing.
    const PINS: purifier_boards::SegmentPins = purifier_boards::SegmentPins {
        key_labels: [Power, Mode],
        ..MB4.pins
    };
    const PCB: Board = Board {
        routing: Routing::Segment(&PINS),
        ..MB4_BOARD
    };
    let relabelled = purifier_boards::BoardProfile::bind(&purifier_profiles::Product {
        board: &PCB,
        ..mb4::PRODUCT
    });
    assert_eq!(
        relabelled,
        purifier_boards::BoardProfile { pins: PINS, ..MB4 }
    );
}

#[test]
fn the_two_3c_revisions_exchange_keys() {
    for (board, layout, keys) in [
        (MB4, KeyLayout::COMBINED, [Pb(14), Pb(13)]),
        (MB4A, KeyLayout::MODE_WITH_LOCK, [Pb(13), Pb(14)]),
    ] {
        assert_eq!(board.key_layout, layout);
        assert_eq!(board.protocol.properties, PropertyLayout::DirectRpm);
        assert_eq!(board.pins.keys, keys);
        assert_eq!(
            (
                board.pins.radio_uart.instance,
                board.pins.radio_uart.tx,
                board.pins.radio_uart.rx,
                board.pins.radio_uart.alternate_function
            ),
            (1, Pb(6), Pb(7), 0)
        );
        assert_eq!(
            (
                board.pins.particles.uart.instance,
                board.pins.particles.uart.tx,
                board.pins.particles.uart.rx
            ),
            (2, Pa(2), Pa(3))
        );
        assert_eq!(
            (
                board.pins.eeprom().scl,
                board.pins.eeprom().sda,
                board.pins.eeprom().instance,
                board.pins.eeprom().pin_mux
            ),
            (Pb(10), Pb(11), 2, stm32f0_wiring::I2cPinMux::Alternate(1))
        );
        assert_eq!(board.pins.climate(), None);
        assert_eq!(
            (
                board.pins.motor.drive.pin,
                board.pins.motor.drive.timer,
                board.pins.motor.drive.channel,
                board.pins.motor.feedback
            ),
            (Pb(0), 3, 3, Pa(5))
        );
        assert_eq!(
            (board.pins.door.pin, board.pins.buzzer.pin),
            (Pb(12), Pa(7))
        );
        assert_eq!(board.pins.held_low, Some(Pb(2)));
        assert_eq!(board.pins.normal_boot_high, None);
        assert_eq!(board.pins.particles.control, Some(Pa(8)));
        let panel = board.display_bus().expect("3C panel route");
        assert_eq!(
            (panel.clock, panel.data, panel.strobe),
            (Pb(8), Pb(9), None)
        );
    }
}

#[test]
fn four_lite_separates_storage_and_climate() {
    let board = RMB1;
    assert_eq!(board.key_layout, KeyLayout::MODE_WITH_WAKE);
    assert_eq!(board.protocol.properties, PropertyLayout::Indexed);
    assert_eq!(board.pins.keys, [Pb(14), Pb(15)]);
    assert_eq!(
        (
            board.pins.radio_uart.instance,
            board.pins.radio_uart.tx,
            board.pins.radio_uart.rx
        ),
        (2, Pa(2), Pa(3))
    );
    assert_eq!(
        (
            board.pins.particles.uart.instance,
            board.pins.particles.uart.tx,
            board.pins.particles.uart.rx
        ),
        (1, Pa(9), Pa(10))
    );
    assert_eq!(
        (
            board.pins.eeprom().scl,
            board.pins.eeprom().sda,
            board.pins.eeprom().instance,
            board.pins.eeprom().pin_mux
        ),
        (Pb(8), Pb(9), 1, stm32f0_wiring::I2cPinMux::Alternate(1))
    );
    let climate = board.pins.climate().unwrap();
    assert_eq!(
        (climate.scl, climate.sda, climate.devices[0].address),
        (Pf(6), Pf(7), 0x44)
    );
    assert_eq!(
        (
            board.pins.motor.drive.pin,
            board.pins.motor.drive.timer,
            board.pins.motor.drive.channel,
            board.pins.motor.feedback
        ),
        (Pa(4), 14, 1, Pa(6))
    );
    assert_eq!(
        (
            board.pins.door.pin,
            board.pins.buzzer.pin,
            board.pins.normal_boot_high
        ),
        (Pb(4), Pb(1), Some(Pa(11)))
    );
    assert_eq!(board.pins.held_low, None);
    assert_eq!(board.pins.particles.control, None);
    let panel = board.display_bus().expect("4 Lite panel route");
    assert_eq!(
        (panel.clock, panel.data, panel.strobe),
        (Pb(7), Pb(11), Some(Pb(10)))
    );
}

#[test]
fn no_active_signal_shares_a_pad() {
    for b in [MB4, MB4A, RMB1] {
        assert_eq!(
            (b.pins.radio_uart.baud, b.pins.particles.uart.baud),
            (115_200, 9600)
        );
        assert_eq!(b.pins.eeprom().devices[0].address, 0x50);
        let mut pins = vec![
            b.pins.radio_uart.tx,
            b.pins.radio_uart.rx,
            b.pins.particles.uart.tx,
            b.pins.particles.uart.rx,
            b.pins.eeprom().scl,
            b.pins.eeprom().sda,
            b.pins.keys[0],
            b.pins.keys[1],
            b.pins.door.pin,
            b.pins.motor.feedback,
            b.pins.motor.drive.pin,
            b.pins.buzzer.pin,
        ];
        if let Some(panel) = b.pins.panel {
            pins.extend([panel.clock, panel.data]);
            pins.extend(panel.strobe);
        }
        pins.extend(b.pins.particles.control);
        pins.extend(b.pins.held_low);
        pins.extend(b.pins.normal_boot_high);
        if let Some(c) = b.pins.climate() {
            pins.extend([c.scl, c.sda]);
        }
        for (i, pin) in pins.iter().enumerate() {
            assert!(!pins[..i].contains(pin), "{} {pin:?}", b.protocol.radio_id);
        }
    }
}

#[test]
fn the_resolved_register_routes_preserve_motor_and_watchdog_contracts() {
    for (board, expected_motor, expected_buzzer, dma, eeprom_base) in [
        (
            MB4,
            (3, 3, 1, 0x4000_0400, 1 << 1),
            (14, 1, 4, 0x4000_2000, 1 << 8),
            3,
            0x4000_5800,
        ),
        (
            MB4A,
            (3, 3, 1, 0x4000_0400, 1 << 1),
            (14, 1, 4, 0x4000_2000, 1 << 8),
            3,
            0x4000_5800,
        ),
        (
            RMB1,
            (14, 1, 4, 0x4000_2000, 1 << 8),
            (3, 4, 1, 0x4000_0400, 1 << 1),
            5,
            0x4000_5400,
        ),
    ] {
        let resources = board.resources;
        for (route, expected) in [
            (resources.motor, expected_motor),
            (resources.buzzer, expected_buzzer),
        ] {
            assert_eq!(
                (
                    route.timer.timer,
                    route.timer.channel,
                    route.alternate_function,
                    route.base,
                    route.enable
                ),
                expected
            );
            assert_eq!(route.prescaler, 47);
        }
        let timebase = resources.safety;
        assert_eq!(
            (
                timebase.timebase_timer,
                timebase.timebase_base,
                timebase.timebase_enable,
                timebase.timebase_prescaler,
                timebase.timebase_reload
            ),
            (6, 0x4000_1000, 1 << 4, 47_999, 65_535)
        );
        assert_eq!(timebase.systick_reload, 959_999);
        assert_eq!((timebase.watchdog.pr, timebase.watchdog.rlr), (0, 1999));
        assert_eq!((resources.radio.brr, resources.particles.brr), (417, 5000));
        assert_eq!(resources.radio_dma_channel, dma);
        assert_eq!(
            (
                resources.eeprom.setup.base,
                resources.eeprom.setup.timing,
                resources.eeprom.address
            ),
            (eeprom_base, 0x30e3_3a3b, 0x50)
        );
    }
    let (climate, conversion) = RMB1.resources.climate.unwrap();
    assert_eq!(conversion.delay_ms(), 10);
    assert!(MB4.resources.climate.is_none());
    assert!(MB4A.resources.climate.is_none());
    assert_eq!(
        (
            climate.setup.base,
            climate.setup.timing,
            climate.setup.pin_mux,
            climate.address
        ),
        (
            0x4000_5800,
            0x30e3_3a3b,
            stm32f0_wiring::I2cPinMux::Fixed,
            0x44
        )
    );
}

#[test]
fn particle_recovery_uses_the_substituted_board() {
    use purifier_profiles::{
        Model,
        boards::{Board, ParticleControl},
    };
    const BASE: &purifier_profiles::Product = Model::Mb3.product();
    static BOARD: Board = Board {
        particle_control: ParticleControl::Fixed,
        ..*BASE.board
    };
    let product = purifier_profiles::Product {
        board: &BOARD,
        ..*BASE
    };
    assert_eq!(purifier_boards::particle_recovery_ms(product.board), None);
}
