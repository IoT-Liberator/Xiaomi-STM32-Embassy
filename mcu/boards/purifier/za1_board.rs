//! Smartmi Air Purifier · za1 (provisional). See za1_board/routing.rs for bus and pin assignments.
use super::*;
// Device addresses and electrical limits live in mcu/crates/drivers/timing.rs.
// See mcu/crates/bus-config/src/clock.rs for clock selection and spi.rs
// for the display divider. GPIO and peripheral assignments are in routing.rs.
use crate::devices::*;
use bus_config::SpiPort;
use bus_config::{I2cBus, UartPort};
use processors::gd32f30x::GD32F30X_RE as CHIP;
use processors::gd32f30x::SPI_10MHZ;

const SYSTEM_CLOCK_HZ: u32 = 120 * MEGAHERTZ;
include!("za1_board/routing.rs");

/// Smartmi Air Purifier assembly and bus topology.
pub const ZA1_BOARD: Board = Board {
    key: "za1",
    id: "za1 (provisional)",
    revision: Evidence::Unknown,
    marking: Evidence::Unknown,
    routing: Routing::Hal(crate::Hardware::Za1Board),
    #[cfg(not(target_arch = "arm"))]
    host_routing: Some(routes::HOST),
    contacts: Contacts {
        door: OpenLevel::High,
        lid: None,
    },
    buzzer: Buzzer::Sequenced,
    stages: Stages::None,
    indicator_channels: (3, 2),
    motor_timer: routes::MOTOR_TIMER,
    processor: &CHIP,
    clocks: CHIP.clocks.resolve(Oscillator::Internal, SYSTEM_CLOCK_HZ),
    buses: Buses {
        spi: Some(SpiPort::new(routes::DISPLAY, SSD1320, SPI_10MHZ)),
        i2c: &[
            I2cBus::standard(routes::storage, &[EEPROM, RFID]),
            I2cBus::standard(routes::climate, &[SHT3X, SGP30]),
        ],
        serial: &[
            UartPort::new(routes::RADIO, RADIO),
            UartPort::new(routes::PARTICLES, PARTICLES),
            UartPort::new(routes::GESTURES, GESTURES),
        ],
    },
    reservations: Reservations::NONE,
    reset: ResetCircuit::POWER_ON_BACKED,
    climate: Some(Climate::Periodic),
    gas: Some(GasPort::Fitted),
    alternate_reader: false,
    particle_control: ParticleControl::Scheduled {
        recovery_low_ms: None,
    },
};
