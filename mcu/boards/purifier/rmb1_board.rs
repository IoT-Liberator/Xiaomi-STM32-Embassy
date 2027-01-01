//! Xiaomi Smart Air Purifier 4 Lite · rmb1 (provisional). See rmb1_board/pins.rs for physical pin assignments.
mod pins;
use super::*;
// Device addresses and electrical limits live in mcu/crates/drivers/timing.rs.
// mcu/crates/bus-config/src resolves rates from those limits and this clock tree.
use crate::devices::*;
use bus_config::{I2cBus, UartPort};
use processors::stm32f030::STM32F030C8 as CHIP;

/// Xiaomi Smart Air Purifier 4 Lite assembly and bus topology.
pub const RMB1_BOARD: Board = Board {
    key: "rmb1",
    id: "rmb1 (provisional)",
    revision: Evidence::Unknown,
    marking: Evidence::Unknown,
    routing: Routing::Segment(&pins::PINS),
    processor: &CHIP,
    clocks: CHIP.clocks.resolve(Oscillator::Internal, 48_000_000),
    buses: Buses {
        spi: None,
        i2c: &[
            I2cBus::standard(1, &[EEPROM]),
            I2cBus::standard(2, &[SHT4X]),
        ],
        serial: &[UartPort::new(2, RADIO), UartPort::new(1, PARTICLES)],
    },
    reservations: Reservations::NONE.with_radio_dma().with_motor_latch(),
    reset: ResetCircuit::POWER_ON,
    climate: Some(Climate::WholePercent),
    gas: None,
    alternate_reader: false,
    particle_recovery_ms: None,
};
