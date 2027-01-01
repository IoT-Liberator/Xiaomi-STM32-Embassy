//! Independent pin and register expectations from the 72932f29 assemblies
//! and the documented board pinouts.
//! Do not generate these expectations from MCU routing.
use crate::{
    assembly::{BusPins, OledBus, Panel, Pin, Product, UartPins, NONE},
    devices::led_digits::Wires,
};

const A: u8 = 0;
const B: u8 = 1;
const C: u8 = 2;
const D: u8 = 3;
const F: u8 = 5;

/// Register scheme used by a recorded UART route.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UartMux {
    /// F1-style fixed UART pins, with the AFIO register checked independently.
    Fixed,
    /// F0/F4 alternate-function selector on both pads.
    Alternate(u32),
    /// A legacy virtual route without an independent register witness.
    Unknown,
}

/// TX and RX are named from the MCU's perspective.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct UartPads {
    pub wires: UartPins,
    pub mux: UartMux,
}

const fn uart(tx: Pin, rx: Pin, mux: UartMux) -> Option<UartPads> {
    Some(UartPads {
        wires: UartPins { tx, rx },
        mux,
    })
}

use UartMux::{Alternate, Fixed, Unknown};

struct Reference {
    id: &'static str,
    vectors: u32,
    uart: (usize, usize, Option<usize>),
    uart_pads: [Option<UartPads>; 3],
    i2c: &'static [BusPins],
    panel: Panel,
    motor: (Pin, Pin, Pin),
    contacts: (Pin, Option<Pin>),
    keys: &'static [(Pin, bool)],
    particles: Pin,
    sound: (Pin, Pin),
    lights: &'static [Pin],
}

const REFERENCE: &[Reference] = &[
    Reference {
        id: "mb3",
        vectors: 0x0800_c200,
        uart: (1, 6, None),
        uart_pads: [
            uart((A, 9), (A, 10), Alternate(7)),
            uart((A, 11), (A, 12), Alternate(8)),
            None,
        ],
        i2c: &[(1, (B, 6), (B, 7)), (3, (A, 8), (C, 9))],
        panel: Panel::Ssd1327 {
            dc: (B, 14),
            reset: (C, 6),
        },
        // PC2 is a fixture-only brake hypothesis. The physical board leaves
        // it unconfigured. Its electrical role and polarity remain unknown.
        motor: ((A, 1), (A, 0), (C, 2)),
        contacts: ((B, 4), None),
        keys: &[((C, 12), false)],
        particles: (A, 15),
        sound: ((C, 8), NONE),
        lights: &[(A, 6), (A, 7), (B, 0)],
    },
    Reference {
        id: "meb1",
        vectors: 0x0800_8000,
        uart: (1, 2, None),
        uart_pads: [
            uart((B, 6), (B, 7), Alternate(7)),
            uart((A, 2), (A, 3), Alternate(7)),
            None,
        ],
        i2c: &[(1, (B, 8), (B, 9)), (3, (A, 8), (C, 9))],
        panel: Panel::Ssd1327 {
            dc: (C, 6),
            reset: (B, 14),
        },
        motor: ((B, 5), (B, 4), NONE),
        contacts: ((A, 5), None),
        keys: &[],
        particles: (A, 0),
        sound: ((A, 7), (A, 1)),
        lights: &[(A, 9), (C, 7), (C, 8), (A, 15), (B, 10)],
    },
    Reference {
        id: "mb4",
        vectors: 0x0800_2000,
        uart: (1, 2, None),
        uart_pads: [
            uart((B, 6), (B, 7), Alternate(0)),
            uart((A, 2), (A, 3), Alternate(1)),
            None,
        ],
        i2c: &[(2, (B, 10), (B, 11))],
        panel: Panel::Digits(Wires::Two {
            clock: (B, 8),
            data: (B, 9),
        }),
        motor: ((B, 0), (A, 5), (B, 2)),
        contacts: ((B, 12), None),
        keys: &[((B, 14), false), ((B, 13), false)],
        particles: (A, 8),
        sound: ((A, 7), NONE),
        lights: &[],
    },
    Reference {
        id: "mb4a",
        vectors: 0x0800_2000,
        uart: (1, 2, None),
        uart_pads: [
            uart((B, 6), (B, 7), Alternate(0)),
            uart((A, 2), (A, 3), Alternate(1)),
            None,
        ],
        i2c: &[(2, (B, 10), (B, 11))],
        panel: Panel::Digits(Wires::Two {
            clock: (B, 8),
            data: (B, 9),
        }),
        motor: ((B, 0), (A, 5), (B, 2)),
        contacts: ((B, 12), None),
        keys: &[((B, 13), false), ((B, 14), false)],
        particles: (A, 8),
        sound: ((A, 7), NONE),
        lights: &[],
    },
    Reference {
        id: "mb5",
        vectors: 0x0800_8000,
        uart: (1, 4, None),
        uart_pads: [
            uart((A, 9), (A, 10), Fixed),
            uart((C, 10), (C, 11), Fixed),
            None,
        ],
        i2c: &[(1, (B, 6), (B, 7))],
        panel: Panel::Ssd1327 {
            dc: (B, 14),
            reset: (C, 6),
        },
        motor: ((A, 1), (A, 0), NONE),
        contacts: ((B, 4), Some((D, 2))),
        keys: &[((B, 10), false), ((B, 11), false), ((C, 12), false)],
        particles: (A, 15),
        sound: ((C, 8), NONE),
        lights: &[(A, 6), (A, 7), (B, 0)],
    },
    Reference {
        id: "mb5a",
        vectors: 0x0800_c200,
        uart: (1, 3, None),
        uart_pads: [uart((A, 9), (A, 10), Unknown), None, None],
        i2c: &[(1, (B, 6), (B, 7))],
        panel: Panel::Ssd1327 {
            dc: (B, 14),
            reset: (C, 6),
        },
        motor: ((A, 1), (A, 0), NONE),
        contacts: ((B, 4), Some((D, 2))),
        keys: &[((B, 10), false), ((C, 9), false), ((C, 12), false)],
        particles: (A, 15),
        sound: ((C, 8), NONE),
        lights: &[(A, 6), (A, 7), (B, 0)],
    },
    Reference {
        id: "rmb1",
        vectors: 0x0800_2000,
        uart: (2, 1, None),
        uart_pads: [
            uart((A, 2), (A, 3), Alternate(1)),
            uart((A, 9), (A, 10), Alternate(1)),
            None,
        ],
        i2c: &[(1, (B, 8), (B, 9)), (2, (F, 6), (F, 7))],
        panel: Panel::Digits(Wires::Three {
            strobe: (B, 10),
            clock: (B, 7),
            data: (B, 11),
        }),
        motor: ((A, 4), (A, 6), NONE),
        contacts: ((B, 4), None),
        keys: &[((B, 14), false), ((B, 15), false)],
        particles: NONE,
        sound: ((B, 1), NONE),
        lights: &[],
    },
    Reference {
        id: "vb4",
        vectors: 0x0800_8000,
        uart: (4, 2, None),
        uart_pads: [
            uart((C, 10), (C, 11), Fixed),
            uart((A, 2), (A, 3), Fixed),
            None,
        ],
        i2c: &[(2, (B, 10), (B, 11))],
        panel: Panel::Ssd1327 {
            dc: (C, 6),
            reset: (C, 7),
        },
        motor: ((B, 8), (B, 9), NONE),
        contacts: ((C, 4), Some((A, 5))),
        keys: &[((B, 7), false), ((B, 6), false), ((B, 0), false)],
        particles: (A, 1),
        sound: ((C, 9), NONE),
        lights: &[(A, 9), (A, 10), (A, 11)],
    },
    Reference {
        id: "za1",
        vectors: 0x0800_2000,
        uart: (2, 4, Some(1)),
        uart_pads: [
            uart((A, 2), (A, 3), Fixed),
            uart((C, 10), (C, 11), Fixed),
            uart((A, 9), (A, 10), Fixed),
        ],
        i2c: &[(1, (B, 6), (B, 7)), (2, (B, 10), (B, 11))],
        panel: Panel::Ssd1320 {
            dc: (B, 14),
            reset: (C, 6),
        },
        motor: ((A, 1), (A, 0), NONE),
        contacts: ((B, 4), None),
        keys: &[((C, 7), true), ((C, 15), false)],
        particles: (A, 15),
        sound: ((C, 8), NONE),
        lights: &[(A, 6), (A, 7), (B, 0), (B, 1)],
    },
];

fn reference(selector: &str) -> &'static Reference {
    REFERENCE
        .iter()
        .find(|r| r.id == selector)
        .unwrap_or_else(|| panic!("no independent pin reference for {selector}"))
}

/// Fitted UART pad expectations in radio, particle sensor and control order.
pub fn uart_pads(selector: &str) -> [Option<UartPads>; 3] {
    reference(selector).uart_pads
}

/// Check the independently recorded connections before either side of a
/// paired run. No fixture here constructs or reconfigures a virtual appliance.
pub fn assert_matches(selector: &str, p: &Product) {
    let r = reference(selector);
    assert_eq!(p.id, r.id, "assembly selector");
    assert_eq!(p.vectors, r.vectors, "{} vectors", r.id);
    let gesture_uart = p.gestures.map(|port| {
        assert_eq!(port.device.baud, 9_600, "{} gesture baud", r.id);
        usize::from(port.instance)
    });
    assert_eq!((p.miio, p.particles, gesture_uart), r.uart, "{} UART", r.id);
    assert_eq!(
        p.uart_pins,
        r.uart_pads.map(|route| route.map(|pad| pad.wires)),
        "{} UART pads",
        r.id
    );
    assert_eq!(p.i2c_pins().collect::<Vec<_>>(), r.i2c, "{} I²C", r.id);
    assert_eq!(p.pulses_per_rev, 15, "{} reference tachometer", r.id);
    assert_eq!(p.panel, r.panel, "{} display", r.id);
    if matches!(p.panel, Panel::Ssd1327 { .. } | Panel::Ssd1320 { .. }) {
        assert_eq!(
            p.oled_bus,
            Some(OledBus {
                instance: 2,
                cs: (B, 12),
                clock: (B, 13),
                mosi: (B, 15)
            }),
            "{} OLED bus",
            r.id
        );
    }
    assert_eq!(
        (p.fan_clock, p.fan_fg, p.fan_brake),
        r.motor,
        "{} motor",
        r.id
    );
    assert_eq!((p.guard, p.lid), r.contacts, "{} contacts", r.id);
    use purifier_profiles::boards::{Contacts, OpenLevel};
    assert_eq!(
        p.contact_levels(),
        Contacts {
            door: OpenLevel::High,
            lid: r.contacts.1.map(|_| OpenLevel::High),
        },
        "{} reference contacts open high",
        r.id
    );
    assert_eq!(p.keys, r.keys, "{} keys", r.id);
    assert_eq!(p.particle_control, r.particles, "{} particle enable", r.id);
    assert_eq!((p.buzzer, p.strike), r.sound, "{} sound", r.id);
    assert_eq!(p.indicators, r.lights, "{} indicators", r.id);
}

#[test]
fn assembled_routes_match_independent_pin_reference() {
    use crate::assembly::PRODUCTS;
    assert_eq!(PRODUCTS.len(), REFERENCE.len());
    for r in REFERENCE {
        let p = Product::by_id(r.id).unwrap_or_else(|| panic!("missing {}", r.id));
        assert_matches(r.id, p);
    }
}

#[test]
#[should_panic(expected = "mb3 UART")]
fn the_reference_rejects_a_swapped_sensor_and_radio_before_boot() {
    let mut board = crate::assembly::MB3;
    std::mem::swap(&mut board.particles, &mut board.miio);
    assert_matches("mb3", &board);
}

#[test]
#[should_panic(expected = "mb3 UART pads")]
fn the_reference_rejects_reversed_tx_and_rx_on_the_same_controller() {
    let mut board = crate::assembly::MB3;
    let pins = board.uart_pins[0].as_mut().unwrap();
    std::mem::swap(&mut pins.tx, &mut pins.rx);
    assert_matches("mb3", &board);
}
