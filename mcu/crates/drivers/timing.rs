//! Electrical contracts used by device drivers and board inspection.
//! These declarations remain available when a build omits a display
//! driver or an I²C discovery path. A compatible command set alone does
//! not establish a fitted part or edge rates on a particular PCB.

use bus_config::{I2cDevice, SpiDevice, SpiMode, UartDevice};

/// SSD1327 Rev 1.8 table 12-4, four-wire bus. Cover both VCI ranges
/// because the fitted panel supply is not a measured input.
pub const SSD1327: SpiDevice = SpiDevice {
    name: "SSD1327",
    mode: SpiMode::Mode0,
    cycle_ns: 220,
    pulse_ns: (25, 20),
    address_ns: (15, 15),
    select_ns: (20, 10),
    data_ns: (15, 30),
    edge_ns: 15,
};

/// SSD1320 Rev 1.0 table 9-4. The panel link idles high.
pub const SSD1320: SpiDevice = SpiDevice {
    name: "SSD1320",
    mode: SpiMode::Mode3,
    cycle_ns: 66,
    pulse_ns: (20, 20),
    address_ns: (15, 15),
    select_ns: (20, 10),
    data_ns: (15, 15),
    edge_ns: 15,
};

/// Addressed EEPROM with a separate internal page-write interval.
pub const EEPROM: I2cDevice = I2cDevice {
    name: "24Cxx",
    address: 0x50,
    max_hz: 400_000,
};
/// Shared ceiling for the supported contactless reader variants.
pub const RFID: I2cDevice = I2cDevice {
    name: "RFID",
    address: 0x28,
    max_hz: 400_000,
};
/// Periodic climate sensor.
pub const SHT3X: I2cDevice = I2cDevice {
    name: "SHT3x",
    address: 0x44,
    max_hz: 400_000,
};
/// Single-shot climate sensor.
pub const SHT4X: I2cDevice = I2cDevice {
    name: "SHT4x",
    address: 0x44,
    max_hz: 400_000,
};
/// Air-quality sensor.
pub const SGP30: I2cDevice = I2cDevice {
    name: "SGP30",
    address: 0x58,
    max_hz: 400_000,
};
/// The gas probe cannot establish the capabilities of an unknown responder.
pub const GAS_PROBE: I2cDevice = I2cDevice {
    name: "gas probe",
    address: SGP30.address,
    max_hz: 100_000,
};
/// Dedicated capacitive controller, known only in Standard mode.
pub const TOUCH: I2cDevice = I2cDevice {
    name: "touch",
    address: 0x10,
    max_hz: 100_000,
};
/// Shared capacitive controller, known only in Standard mode.
pub const CKS05T: I2cDevice = I2cDevice {
    name: "CKS05T",
    address: 0x15,
    max_hz: 100_000,
};

/// Radio command link.
pub const RADIO: UartDevice = UartDevice {
    name: "radio",
    baud: 115_200,
};
/// Particle frames and diagnostic exchanges.
pub const PARTICLES: UartDevice = UartDevice {
    name: "particles",
    baud: 9600,
};
/// Gesture input.
pub const GESTURES: UartDevice = UartDevice {
    name: "gestures",
    baud: 9600,
};
