//! HAL bindings for the physical assemblies in mcu/boards/purifier.
//! Each HAL adapter consumes its assembly's schematic. The pinout macro
//! supplies peripheral ownership, EXTI masks and timer routes.
#[cfg(all(feature = "hal", not(fixed_buzzer_gate)))]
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
pub(crate) const RESOURCES: purifier_profiles::resources::Resources =
    match ACTIVE_TARGET.product().resolve_resources() {
        Ok(plan) => plan,
        Err(_) => panic!("incompatible board resources"),
    };

#[cfg(feature = "hal")]
pub(crate) const ACTIVE_MOTOR: purifier_profiles::motor::MotorProfile =
    purifier_profiles::wire::product(ACTIVE_MODEL).motor;

#[cfg(feature = "hal")]
pub(crate) const ACTIVE_CONTACTS: purifier_profiles::boards::Contacts =
    ACTIVE_TARGET.product().board.contacts;

// The schematic is also the typed pin binding. Build-time selection uses the
// physical assembly file, not a second list of products.
#[cfg(feature = "hal")]
pub(crate) mod wiring {
    use super::pinout::{bind_schematic, board_catalogue, pinout};
    include!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../purifier/",
        env!("PURIFIER_BOARD_FILE")
    ));
}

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
