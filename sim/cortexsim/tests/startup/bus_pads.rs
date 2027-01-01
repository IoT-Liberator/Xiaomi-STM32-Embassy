//! Check fitted and reserved serial pads on the running native image.
//! These register expectations are recorded independently of board declarations.
//! GD32 values are the model's CRL/CRH encodings, with no inference about
//! real rise times or the behavior of unfitted diagnostic equipment.

use crate::harness::unit::{MiioLink, Unit};
use cortexsim_core::cpu::Memory;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Configuration {
    F412 {
        mode: u32,
        alternate: Option<u32>,
        pull: u32,
        speed: u32,
        open_drain: u32,
    },
    Gd32(u32),
}

const fn alternate(af: u32, pull: u32, speed: u32) -> Configuration {
    Configuration::F412 {
        mode: 2,
        alternate: Some(af),
        pull,
        speed,
        open_drain: 0,
    }
}

const fn output(pull: u32) -> Configuration {
    Configuration::F412 {
        mode: 1,
        alternate: None,
        pull,
        speed: 0,
        open_drain: 0,
    }
}

use Configuration::Gd32;

type Pad = (&'static str, Configuration, Option<bool>);

const MB3: &[Pad] = &[
    ("PA9", alternate(7, 0, 1), None),  // Radio TX
    ("PA10", alternate(7, 0, 0), None), // Radio RX
    ("PA11", alternate(8, 0, 1), None), // Particles TX
    ("PA12", alternate(8, 0, 0), None), // Particles RX
    ("PB12", output(0), Some(true)),    // Display CS
    ("PB13", alternate(5, 2, 3), None), // Display SCK
    ("PB15", alternate(5, 0, 3), None), // Display MOSI
    ("PB14", output(0), None),          // Display data/command
    ("PC6", output(0), None),           // Display reset
];

const MEB1: &[Pad] = &[
    ("PB6", alternate(7, 0, 3), None),  // Radio TX
    ("PB7", alternate(7, 0, 3), None),  // Radio RX
    ("PA2", alternate(7, 0, 3), None),  // Particles TX
    ("PA3", alternate(7, 0, 3), None),  // Particles RX
    ("PA11", alternate(8, 0, 3), None), // Reserved diagnostic TX
    ("PA12", alternate(8, 0, 3), None), // Reserved diagnostic RX
    ("PB12", output(1), Some(true)),    // Display CS
    ("PB13", alternate(5, 0, 2), None), // Display SCK
    ("PB15", alternate(5, 0, 2), None), // Display MOSI
    ("PC6", output(0), None),           // Display data/command
    ("PB14", output(0), None),          // Display reset
    ("PC14", output(1), Some(true)),    // Held high at boot
];

const MB5: &[Pad] = &[
    ("PA9", Gd32(10), None),        // Radio TX
    ("PA10", Gd32(4), None),        // Radio RX
    ("PC10", Gd32(10), None),       // Particles TX
    ("PC11", Gd32(4), None),        // Particles RX
    ("PA2", Gd32(10), Some(false)), // Reserved diagnostic TX
    ("PA3", Gd32(4), None),         // Reserved diagnostic RX
    ("PB12", Gd32(2), Some(true)),  // Display CS
    ("PB13", Gd32(9), None),        // Display SCK
    ("PB15", Gd32(9), None),        // Display MOSI
    ("PB14", Gd32(2), None),        // Display data/command
    ("PC6", Gd32(2), None),         // Display reset
];

const VB4: &[Pad] = &[
    ("PC10", Gd32(10), None),        // Radio TX
    ("PC11", Gd32(4), None),         // Radio RX
    ("PA2", Gd32(10), None),         // Particles TX
    ("PA3", Gd32(4), None),          // Particles RX
    ("PC12", Gd32(10), Some(false)), // Reserved diagnostic TX
    ("PD2", Gd32(4), None),          // Reserved diagnostic RX
    ("PB12", Gd32(2), Some(true)),   // Display CS
    ("PB13", Gd32(9), None),         // Display SCK
    ("PB15", Gd32(9), None),         // Display MOSI
    ("PC6", Gd32(2), None),          // Display data/command
    ("PC7", Gd32(2), None),          // Display reset
];

const ZA1: &[Pad] = &[
    ("PA2", Gd32(10), None),       // Radio TX
    ("PA3", Gd32(4), None),        // Radio RX
    ("PC10", Gd32(11), None),      // Particles TX
    ("PC11", Gd32(4), None),       // Particles RX
    ("PA9", Gd32(11), None),       // Gesture TX
    ("PA10", Gd32(4), None),       // Gesture RX
    ("PB12", Gd32(2), Some(true)), // Display CS
    ("PB13", Gd32(9), None),       // Display SCK
    ("PB15", Gd32(9), None),       // Display MOSI
    ("PB14", Gd32(2), None),       // Display data/command
    ("PC6", Gd32(2), None),        // Display reset
];

#[test]
fn uart_and_display_pad_configuration_at_boot() {
    let mut unit = Unit::startup();
    let pads = match unit.id {
        "mb3" => MB3,
        "meb1" => MEB1,
        "mb5" => MB5,
        "vb4" => VB4,
        "za1" => ZA1,
        id => panic!("missing independent boot pad expectations for {id}"),
    };
    unit.run(1000);
    assert_eq!(unit.resets(), 0);
    let b = &unit.board.b;
    assert!(
        b.host.first("model ").is_some(),
        "boot did not reach the radio"
    );
    for &(name, want, latch) in pads {
        let gp = u32::from(name.as_bytes()[1] - b'A');
        let pin: u32 = name[2..].parse().unwrap();
        let base = match want {
            Configuration::F412 { .. } => 0x4002_0000,
            Gd32(_) => 0x4001_0800,
        } + gp * 0x400;
        let field = |offset, shift, mask| b.mcu.mem.read32(base + offset) >> shift & mask;
        let (actual, latch_offset) = match want {
            Configuration::F412 { .. } => {
                let mode = field(0, 2 * pin, 3);
                let alternate = (mode == 2).then(|| field(0x20 + (pin / 8) * 4, (pin % 8) * 4, 15));
                (
                    Configuration::F412 {
                        mode,
                        alternate,
                        pull: field(0x0c, 2 * pin, 3),
                        speed: field(8, 2 * pin, 3),
                        open_drain: field(4, pin, 1),
                    },
                    0x14,
                )
            }
            Gd32(_) => (Gd32(field((pin / 8) * 4, (pin % 8) * 4, 15)), 0x0c),
        };
        assert_eq!(actual, want, "{} {name} mode", unit.id);
        if let Some(high) = latch {
            assert_eq!(
                field(latch_offset, pin, 1) != 0,
                high,
                "{} {name} idle latch",
                unit.id
            );
        }
    }
}
