//! Xiaomi Smart Air Purifier Elite · meb1 (provisional). See meb1_board/pins.rs for physical pin assignments.
use super::*;
// Device addresses and electrical limits live in mcu/crates/drivers/timing.rs.
// See mcu/crates/bus-config/src/clock.rs for clock selection and spi.rs
// for the display divider. GPIO and peripheral assignments are in pins.rs.
use crate::devices::*;
use bus_config::SpiPort;
use bus_config::{I2cBus, UartPort};
use processors::stm32f412::SPI_HIGH;
use processors::stm32f412::STM32F412RE as CHIP;

/// Xiaomi Smart Air Purifier Elite assembly and bus topology.
pub const MEB1_BOARD: Board = Board {
    key: "meb1",
    id: "meb1 (provisional)",
    revision: Evidence::Unknown,
    marking: Evidence::Unknown,
    routing: Routing::Hal(crate::Hardware::Meb1Board),
    processor: &CHIP,
    clocks: CHIP.clocks.resolve(Oscillator::Internal, 72_000_000),
    buses: Buses {
        spi: Some(SpiPort::new(2, SSD1327, SPI_HIGH)),
        i2c: &[
            I2cBus::fast(1, &[EEPROM, RFID]),
            I2cBus::standard(3, &[SHT4X, CKS05T, GAS_PROBE]),
        ],
        serial: &[UartPort::new(1, RADIO), UartPort::new(2, PARTICLES)],
    },
    reservations: Reservations::NONE,
    reset: ResetCircuit::POWER_ON_BACKED,
    climate: Some(Climate::MilliUnits),
    gas: Some(GasPort::Optional),
    alternate_reader: true,
    particle_recovery_ms: None,
};
