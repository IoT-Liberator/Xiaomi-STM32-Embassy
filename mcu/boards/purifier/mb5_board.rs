//! Xiaomi Smart Air Purifier 4 · mb5 (provisional). See mb5_board/pins.rs for physical pin assignments.
//! The 16 MHz crystal is inferred from the original clock setup.
//! Pulse length includes one extra millisecond for timestamp truncation.
use super::*;
// Device addresses and electrical limits live in mcu/crates/drivers/timing.rs.
// See mcu/crates/bus-config/src/clock.rs for clock selection and spi.rs
// for the display divider. GPIO and peripheral assignments are in pins.rs.
use crate::devices::*;
use bus_config::SpiPort;
use bus_config::{I2cBus, UartPort};
use processors::gd32f30x::GD32F30X_RC as CHIP;
use processors::gd32f30x::SPI_10MHZ;

/// Xiaomi Smart Air Purifier 4 assembly and bus topology.
pub const MB5_BOARD: Board = Board {
    key: "mb5",
    id: "mb5 (provisional)",
    revision: Evidence::Unknown,
    marking: Evidence::Unknown,
    routing: Routing::Hal(crate::Hardware::Mb5Board),
    processor: &CHIP,
    clocks: CHIP
        .clocks
        .resolve(Oscillator::Crystal(16_000_000), 72_000_000),
    buses: Buses {
        spi: Some(SpiPort::new(2, SSD1327, SPI_10MHZ)),
        i2c: &[I2cBus::standard(1, &[EEPROM, SHT4X, RFID])],
        serial: &[UartPort::new(1, RADIO), UartPort::new(4, PARTICLES)],
    },
    reservations: Reservations::NONE,
    reset: ResetCircuit::POWER_ON_BACKED,
    climate: Some(Climate::WholePercent),
    gas: None,
    alternate_reader: false,
    particle_recovery_ms: Some(1101),
};
