//! Reference fixture state and the standalone legacy mb5a assembly.
use super::*;
use purifier_profiles::catalogue::Storage;

const FAMILY_4: Option<&[u8]> = Some(b"smartmi_air_va2\0");

pub(super) const fn eeprom_marker(storage: Storage) -> Option<&'static [u8]> {
    match storage {
        Storage::Records(purifier_profiles::SettingsMap::FullRecords) => Some(b"smartmi_air_ma4\0"),
        Storage::Records(purifier_profiles::SettingsMap::FourRecords) => FAMILY_4,
        _ => None,
    }
}

// Model-only brake and unlabeled country response used by reference runs.
pub(super) const fn fixture_brake(wiring: &PhysicalBoard) -> Pin {
    match wiring.key.as_bytes() {
        b"ac-m6-b01" => (2, 2),
        _ => NONE,
    }
}

pub(super) const fn fixture_bare_country(source: &purifier_profiles::Product) -> bool {
    use purifier_profiles::{catalogue::Protocol, numeric::Session};
    match source.protocol {
        Protocol::Numeric(Session::Factory(profile)) => {
            matches!(profile.radio_id.as_bytes(), b"zhimi.airp.mb4a")
        }
        _ => false,
    }
}

/// Simulator-only 4 revision from the legacy assembly. The PM UART taps on
/// channel 3, but its physical TX/RX pads and the loader ABI are unqualified.
pub static MB5A: Product = Product {
    id: "mb5a",
    name: "Air Purifier 4 (mb5a)",
    chip: &STM32F412RE,
    load: 0x0800_c000,
    vectors: 0x0800_c200,
    transfer: Transfer::Slot,
    hse_hz: 16_000_000,
    particles: 3,
    keys: &[((1, 10), false), ((2, 9), false), ((2, 12), false)],
    uart_pins: [
        Some(UartPins {
            tx: (0, 9),
            rx: (0, 10),
        }),
        None,
        None,
    ],
    board: None,
    loader: None,
    treatment: &[],
    miio: 1,
    gestures: None,
    storage: 1,
    climate_bus: 1,
    climate: Some(Climate::Sht4x),
    gas: false,
    touch: None,
    panel: Panel::Ssd1327 {
        dc: (1, 14),
        reset: (2, 6),
    },
    reader_reset: (1, 8),
    fan_clock: (0, 1),
    fan_fg: (0, 0),
    fan_brake: NONE,
    guard: (1, 4),
    lid: Some((3, 2)),
    particle_control: (0, 15),
    buzzer: (2, 8),
    strike: NONE,
    bare_country: false,
    indicators: &[(0, 6), (0, 7), (1, 0)],
    eeprom_marker: FAMILY_4,
    // The historical model assumes the same device population on this bus.
    parts: I2cDevices::resolve(&[bus_config::I2cBus::standard(
        1,
        &[
            purifier_profiles::devices::EEPROM,
            purifier_profiles::devices::SHT4X,
            purifier_profiles::devices::RFID,
        ],
    )]),
    touch_device: None,
    oled_bus: Some(OledBus {
        instance: 2,
        cs: (1, 12),
        clock: (1, 13),
        mosi: (1, 15),
    }),
    i2c: [Some((1, (1, 6), (1, 7))), None, None],
    held: &[],
};
