//! HAL bindings for the physical assemblies in mcu/boards/purifier.
//! Each HAL adapter consumes its assembly's schematic. The pinout macro
//! supplies peripheral ownership, EXTI masks and timer routes.
#[cfg(all(feature = "ports", not(feature = "wiring-ac-m6-b01")))]
use embassy_stm32::gpio::Level;
#[cfg(any(
    feature = "wiring-meb1",
    feature = "wiring-mb5",
    feature = "wiring-ac-m15-sc-b01",
    feature = "wiring-za1"
))]
pub(crate) mod idle;
#[cfg(feature = "hal")]
mod pinout;
mod profile;

pub use profile::{
    BoardProfile, I2cPads, KeyLayout, KeyLine, PanelBus, Pin, STOCK_APPLICATION_BASE, SegmentPins,
    StandardI2c, TimerOutput, UartPins,
};
// Compose statically so the polled loop carries no registry or extra copies.
#[cfg(mb4)]
/// Resolved inputs and peripherals of mb4.
pub const MB4: BoardProfile = BoardProfile::bind(&purifier_profiles::catalogue::mb4::PRODUCT);
#[cfg(mb4a)]
/// Resolved inputs and peripherals of mb4a.
pub const MB4A: BoardProfile = BoardProfile::bind(&purifier_profiles::catalogue::mb4a::PRODUCT);
#[cfg(rmb1)]
/// Resolved inputs and peripherals of rmb1.
pub const RMB1: BoardProfile = BoardProfile::bind(&purifier_profiles::catalogue::rmb1::PRODUCT);

#[cfg(feature = "hal")]
const ACTIVE_MODEL: purifier_profiles::BufferedModel =
    match purifier_profiles::Target::selected(env!("PURIFIER_BOARD_PRODUCT")) {
        Some(purifier_profiles::Target::Buffered(model)) => model,
        _ => panic!("HAL pin handles require a product with buffered peripheral bindings"),
    };

#[cfg(feature = "hal")]
pub(crate) const ACTIVE_TARGET: purifier_profiles::Target =
    purifier_profiles::Target::Buffered(ACTIVE_MODEL);

#[cfg(feature = "hal")]
pub(crate) const ACTIVE_MOTOR: purifier_profiles::motor::MotorProfile =
    purifier_profiles::wire::product(ACTIVE_MODEL).motor;

#[cfg(feature = "hal")]
pub(crate) const ACTIVE_CONTACTS: purifier_profiles::boards::Contacts =
    ACTIVE_TARGET.product().board.contacts;

// Every linked installer image selects exactly one HAL pin map.
const SELECTED: usize = cfg!(feature = "wiring-ac-m6-b01") as usize
    + cfg!(feature = "wiring-meb1") as usize
    + cfg!(feature = "wiring-mb5") as usize
    + cfg!(feature = "wiring-ac-m15-sc-b01") as usize
    + cfg!(feature = "wiring-za1") as usize;
const _: () = assert!(matches!(SELECTED, 0 | 1), "select one board per ELF");

#[cfg(feature = "wiring-ac-m6-b01")]
#[path = "../../../purifier/ac_m6_b01/pins.rs"]
pub(crate) mod ac_m6_b01;
#[cfg(feature = "wiring-ac-m6-b01")]
pub(crate) use ac_m6_b01 as wiring;
#[cfg(feature = "wiring-meb1")]
#[path = "../../../purifier/meb1_board/pins.rs"]
pub(crate) mod meb1_board;
#[cfg(feature = "wiring-meb1")]
pub(crate) use meb1_board as wiring;
#[cfg(feature = "wiring-mb5")]
#[path = "../../../purifier/mb5_board/pins.rs"]
pub(crate) mod mb5_board;
#[cfg(feature = "wiring-mb5")]
pub(crate) use mb5_board as wiring;
#[cfg(feature = "wiring-ac-m15-sc-b01")]
#[path = "../../../purifier/ac_m15_sc_b01/pins.rs"]
pub(crate) mod ac_m15_sc_b01;
#[cfg(feature = "wiring-ac-m15-sc-b01")]
pub(crate) use ac_m15_sc_b01 as wiring;
#[cfg(feature = "wiring-za1")]
#[path = "../../../purifier/za1_board/pins.rs"]
pub(crate) mod za1_board;
#[cfg(feature = "wiring-za1")]
pub(crate) use za1_board as wiring;

// Apply a pin substitution without borrowing the second PCB's key or wire contracts.
#[cfg(test)]
mod revisions {
    use super::*;
    use purifier_profiles::catalogue::mb4 as product;

    #[test]
    fn swapping_two_compatible_gpio_inputs_changes_only_their_routes() {
        use purifier_profiles::boards::{Board, MB4_BOARD, Routing};
        const PINS: SegmentPins = SegmentPins {
            keys: [Pin::Pb(13), Pin::Pb(14)],
            ..MB4.pins
        };
        const PCB: Board = Board {
            routing: Routing::Segment(&PINS),
            ..MB4_BOARD
        };
        let candidate = BoardProfile::bind(&purifier_profiles::Product {
            board: &PCB,
            ..product::PRODUCT
        });
        assert_ne!(candidate.pins.keys, MB4.pins.keys);
        assert_eq!(candidate.pins.keys, MB4A.pins.keys);
        assert_eq!(candidate, BoardProfile { pins: PINS, ..MB4 });
        assert_ne!(candidate.key_layout, MB4A.key_layout);
        assert_ne!(candidate.protocol, MB4A.protocol);
    }
}
