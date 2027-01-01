//! Smartmi Air Purifier · za1 (provisional). See za1_board/pins.rs for physical pin assignments.
use super::*;
// Device addresses and electrical limits live in mcu/crates/drivers/timing.rs.
// See mcu/crates/bus-config/src/clock.rs for clock selection and spi.rs
// for the display divider. GPIO and peripheral assignments are in pins.rs.
use crate::devices::*;
use bus_config::SpiPort;
use bus_config::{I2cBus, UartPort};
use processors::gd32f30x::GD32F30X_RE as CHIP;
use processors::gd32f30x::SPI_10MHZ;

/// Smartmi Air Purifier assembly and bus topology.
pub const ZA1_BOARD: Board = Board {
    key: "za1",
    id: "za1 (provisional)",
    revision: Evidence::Unknown,
    marking: Evidence::Unknown,
    routing: Routing::Hal(crate::Hardware::Za1Board),
    processor: &CHIP,
    clocks: CHIP.clocks.resolve(Oscillator::Internal, 120_000_000),
    buses: Buses {
        spi: Some(SpiPort::new(2, SSD1320, SPI_10MHZ)),
        i2c: &[
            I2cBus::standard(1, &[EEPROM, RFID]),
            I2cBus::standard(2, &[SHT3X, SGP30]),
        ],
        serial: &[
            UartPort::new(2, RADIO),
            UartPort::new(4, PARTICLES),
            UartPort::new(1, GESTURES),
        ],
    },
    reservations: Reservations::NONE,
    reset: ResetCircuit::POWER_ON_BACKED,
    climate: Some(Climate::Periodic),
    gas: Some(GasPort::Fitted),
    alternate_reader: false,
    particle_recovery_ms: None,
};
