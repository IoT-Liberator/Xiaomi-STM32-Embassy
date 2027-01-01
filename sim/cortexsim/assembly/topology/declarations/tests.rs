use super::*;
use crate::{
    assembly::{ProductBoard, ProductOptions},
    elf::{Elf, Segment},
};
use purifier_profiles::Model;

const SOURCE: &purifier_profiles::Product = Model::Mb3.product();
static HEADLESS: purifier_profiles::Product = purifier_profiles::Product {
    identity: {
        let mut identity = SOURCE.identity;
        identity.id = "fixture-headless";
        identity
    },
    ui: Ui::None,
    ..*SOURCE
};
static HEADLESS_OUTPUTS: Outputs = Outputs::new(&HEADLESS);
static VIRTUAL: Product = resolve(&HEADLESS, &HEADLESS_OUTPUTS);

#[test]
fn buffered_product_can_reuse_a_board_and_omit_the_panel() {
    assert_eq!(VIRTUAL.id, "fixture-headless");
    let reused = VIRTUAL.board.unwrap();
    let original = MB3.board.unwrap();
    assert_eq!(
        (reused.key, reused.id, reused.revision),
        (original.key, original.id, original.revision)
    );
    assert_eq!(VIRTUAL.i2c, MB3.i2c);
    assert!(matches!(VIRTUAL.panel, Panel::None));
    assert!(VIRTUAL.oled_bus.is_none());
    assert_eq!(VIRTUAL.uart_pins, MB3.uart_pins);
    assert_eq!(VIRTUAL.keys, MB3.keys);
    assert_eq!(VIRTUAL.indicators, MB3.indicators);
    assert!(Product::by_id(VIRTUAL.id).is_none());
    let mut board = running(&VIRTUAL);
    assert!(board.dedicated_touch.is_some());
    board.set_key(0, true);
    assert_eq!(board.run_ms(2), cortexsim_core::mcu::Stop::Reached);
}

fn running(product: &'static Product) -> ProductBoard {
    let start = product.vectors;
    let entry = start + 8;
    let vectors = [0x2000_1000u32, entry | 1];
    let mut data = vectors
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .collect::<Vec<_>>();
    data.extend_from_slice(&0xe7feu16.to_le_bytes()); // Loop at the reset target.
    let elf = Elf {
        entry,
        segments: vec![Segment { paddr: start, data }],
        symbols: Vec::new(),
        markers: Vec::new(),
    };
    ProductBoard::from_image(product, elf, start, ProductOptions::streaming())
        .expect("virtual appliance")
}

#[test]
fn primary_key_polarity_follows_the_board_not_the_gesture_profile() {
    const BASE: &purifier_profiles::Product = Model::Mb5.product();
    static TEST_WIRING: Schematic = Schematic {
        key_line: KeyLine::ActiveHigh,
        ..BASE.board.schematic().unwrap()
    };
    static BOARD: PhysicalBoard = PhysicalBoard {
        routing: BASE.board.routing.with_schematic(&TEST_WIRING),
        ..*BASE.board
    };
    static CANDIDATE: purifier_profiles::Product = purifier_profiles::Product {
        board: &BOARD,
        ..*BASE
    };
    static OUTPUTS: Outputs = Outputs::new(&CANDIDATE);
    static VIRTUAL: Product = resolve(&CANDIDATE, &OUTPUTS);

    assert_eq!(
        MB5.keys,
        &[((1, 10), false), ((1, 11), false), ((2, 12), false)]
    );
    assert_eq!(
        VIRTUAL.keys,
        &[((1, 10), true), ((1, 11), false), ((2, 12), false)]
    );
    let mut machine = running(&VIRTUAL);
    let sys = machine.mcu.sys.clone();
    assert!(!sys.p.f4.level(1, 10), "high-active key starts released");
    assert!(
        sys.p.f4.level(1, 11),
        "low-active neighbour starts released"
    );
    machine.set_key(0, true);
    assert_eq!(machine.run_ms(2), cortexsim_core::mcu::Stop::Reached);
    assert!(sys.p.f4.level(1, 10), "active key drives high");
    assert!(sys.p.f4.level(1, 11), "neighbour stays released");
    machine.set_key(0, false);
    assert_eq!(machine.run_ms(2), cortexsim_core::mcu::Stop::Reached);
    assert!(
        !sys.p.f4.level(1, 10),
        "release restores the inactive level"
    );
}

#[test]
fn replacing_the_tachometer_changes_only_the_counted_edges() {
    use purifier_profiles::motor::Drive;
    static OTHER: purifier_profiles::Product = purifier_profiles::Product {
        drive: {
            let Drive::Pulse(mut pulse) = SOURCE.drive else {
                panic!("expected pulse fixture")
            };
            pulse.pulses_per_rev = 12;
            Drive::Pulse(pulse)
        },
        ..*SOURCE
    };
    static OUTPUTS: Outputs = Outputs::new(&OTHER);
    static BOARD: Product = resolve(&OTHER, &OUTPUTS);
    let original = running(&MB3);
    let changed = running(&BOARD);
    let reference = original.fan.borrow();
    let replacement = changed.fan.borrow();
    assert_eq!(
        (reference.pulses_per_rev, replacement.pulses_per_rev),
        (15, 12)
    );
    assert_eq!(
        reference.params.fg_per_clock,
        replacement.params.fg_per_clock
    );
    assert_eq!(MB3.fan_fg, BOARD.fan_fg);
    assert_eq!(MB3.keys, BOARD.keys);
    assert_eq!(MB3.uart_pins, BOARD.uart_pins);
}

#[test]
fn selecting_particle_frames_does_not_select_motor_dynamics() {
    let a = ProductOptions::streaming().fan;
    let b = ProductOptions::default().fan;
    assert_eq!(a.fg_per_clock, b.fg_per_clock);
    assert_eq!(a.tau_up_ms, b.tau_up_ms);
}

#[test]
fn the_optional_gas_probe_is_empty_until_the_test_fits_a_sensor() {
    assert_eq!(MEB1.gas_route().unwrap(), Some((3, 0x58)));
    assert!(running(&MEB1).gas.is_none());
    assert_eq!(ZA1.gas_route().unwrap(), Some((2, 0x58)));
    assert!(running(&ZA1).gas.is_some());
    assert_eq!(MB3.gas_route().unwrap(), None);
    assert!(running(&MB3).gas.is_none());
}

#[test]
fn door_polarity_changes_only_its_virtual_switch() {
    use purifier_profiles::boards::{Contacts, OpenLevel};
    const BASE: &purifier_profiles::Product = Model::Mb5.product();
    static BOARD: PhysicalBoard = PhysicalBoard {
        contacts: Contacts {
            door: OpenLevel::Low,
            ..BASE.board.contacts
        },
        ..*BASE.board
    };
    static CANDIDATE: purifier_profiles::Product = purifier_profiles::Product {
        board: &BOARD,
        ..*BASE
    };
    static OUTPUTS: Outputs = Outputs::new(&CANDIDATE);
    static VIRTUAL: Product = resolve(&CANDIDATE, &OUTPUTS);

    let mut machine = running(&VIRTUAL);
    let sys = machine.mcu.sys.clone();
    let door = || sys.p.f4.level(VIRTUAL.guard.0, VIRTUAL.guard.1);
    let (port, pad) = VIRTUAL.lid.unwrap();
    let lid = || sys.p.f4.level(port, pad);
    assert!(door(), "closed active-low door starts high");
    assert!(!lid(), "closed active-high lid starts low");
    machine.set_guard(true);
    assert_eq!(machine.run_ms(2), cortexsim_core::mcu::Stop::Reached);
    assert!(!door(), "opening drives only the door low");
    assert!(!lid());
    machine.set_guard(false);
    assert_eq!(machine.run_ms(2), cortexsim_core::mcu::Stop::Reached);
    assert!(door());
    assert!(!lid());
}

#[test]
fn virtual_uart_pads_and_control_come_from_the_controller_attachments() {
    const ROUTES: Schematic = SOURCE.board.schematic().unwrap();
    static TEST_WIRING: Schematic = Schematic {
        serial: &[
            // Reverse the record order to ensure lookup uses the controller
            // number. The conflicting pads below must fail joint resolution.
            UartConnection {
                tx: "PC6",
                rx: "PC7",
                control: &[("auxiliary", "PA15"), ("control", "PB9")],
                ..ROUTES.serial[1]
            },
            ROUTES.serial[0],
        ],
        ..ROUTES
    };
    static BOARD: PhysicalBoard = PhysicalBoard {
        routing: SOURCE.board.routing.with_schematic(&TEST_WIRING),
        ..*SOURCE.board
    };
    static PRODUCT: purifier_profiles::Product = purifier_profiles::Product {
        board: &BOARD,
        ..*SOURCE
    };
    static OUTPUTS: Outputs = Outputs::new(&PRODUCT);
    // Projection can be inspected independently. These pads are already
    // claimed by the display and touch controller on the full assembly.
    static WIRED: Product = buffered(&PRODUCT, &OUTPUTS);
    assert!(matches!(
        PRODUCT.resolve_resources(),
        Err(processors::resources::ResourceError::Conflict { .. })
    ));

    assert_eq!((WIRED.miio, WIRED.particles), (1, 6));
    assert_eq!(WIRED.uart_pins[0], MB3.uart_pins[0]);
    assert_eq!(
        WIRED.uart_pins[1],
        Some(UartPins {
            tx: (2, 6),
            rx: (2, 7),
        })
    );
    assert_eq!(WIRED.particle_control, (1, 9));
    assert_eq!(WIRED.panel_pins(), MB3.panel_pins());
    assert_eq!(WIRED.i2c, MB3.i2c);
}

#[test]
fn an_unfitted_climate_sensor_does_not_inherit_the_eeprom_bus() {
    use purifier_profiles::devices::{EEPROM, SHT3X, SHT4X};

    assert_eq!(MB4.parts.route(EEPROM).unwrap(), Some((2, 0x50)));
    assert_eq!(MB4.parts.route(SHT3X).unwrap(), None);
    assert_eq!(MB4.parts.route(SHT4X).unwrap(), None);
    assert!(!MB4.has_climate());
    assert_eq!(RMB1.parts.route(SHT4X).unwrap(), Some((2, 0x44)));
    assert!(RMB1.has_climate());
}

#[test]
fn the_virtual_gesture_peer_follows_the_selected_link_rate() {
    const MODEL: &purifier_profiles::Product = Model::Za1.product();
    static PORTS: [bus_config::UartPort; 3] = {
        let [radio, particles, mut gestures] = *MODEL.board.buses.serial else {
            panic!("expected three physical UARTs")
        };
        gestures.device.baud = 19_200;
        [radio, particles, gestures]
    };
    static BOARD: purifier_profiles::Board = purifier_profiles::Board {
        buses: bus_config::Buses {
            serial: &PORTS,
            ..MODEL.board.buses
        },
        ..*MODEL.board
    };
    static MODEL_WITH_PEER: purifier_profiles::Product = purifier_profiles::Product {
        board: &BOARD,
        ..*MODEL
    };
    static OUTPUTS: Outputs = Outputs::new(&MODEL_WITH_PEER);
    let alternative = resolve(&MODEL_WITH_PEER, &OUTPUTS);
    assert_eq!(alternative.gestures.unwrap().device.baud, 19_200);
    assert_eq!(ZA1.gestures.unwrap().device.baud, 9_600);
    assert_eq!(alternative.uart_pins, ZA1.uart_pins);
    assert_eq!(alternative.miio, ZA1.miio);
    assert_eq!(alternative.particles, ZA1.particles);
}
