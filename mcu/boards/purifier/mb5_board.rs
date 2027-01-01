//! Xiaomi Smart Air Purifier 4 · mb5 (provisional). See mb5_board/routing.rs for bus and pin assignments.
//! The 16 MHz crystal is inferred from the original clock setup.
//! Pulse length includes one extra millisecond for timestamp truncation.
use super::*;
// Device addresses and electrical limits live in mcu/crates/drivers/timing.rs.
// See mcu/crates/bus-config/src/clock.rs for clock selection and spi.rs
// for the display divider. GPIO and peripheral assignments are in routing.rs.
use crate::devices::{PARTICLES, RADIO, SSD1327};
use bus_config::{SpiPort, UartPort};
use processors::gd32f30x::GD32F30X_RC as CHIP;
use processors::gd32f30x::SPI_10MHZ;

const SYSTEM_CLOCK_HZ: u32 = 72 * MEGAHERTZ;
include!("mb5_board/routing.rs");

/// Xiaomi Smart Air Purifier 4 assembly and bus topology.
pub const MB5_BOARD: Board = Board {
    key: "mb5",
    id: "mb5 (provisional)",
    revision: Evidence::Unknown,
    marking: Evidence::Unknown,
    routing: Routing::Hal(crate::Hardware::Mb5Board),
    #[cfg(not(target_arch = "arm"))]
    host_routing: Some(routes::HOST),
    contacts: Contacts {
        door: OpenLevel::High,
        lid: Some(OpenLevel::High),
    },
    buzzer: Buzzer::Sequenced,
    stages: Stages::Ionizer,
    indicator_channels: (2, 0),
    motor_timer: routes::MOTOR_TIMER,
    processor: &CHIP,
    clocks: CHIP
        .clocks
        .resolve(Oscillator::Crystal(16 * MEGAHERTZ), SYSTEM_CLOCK_HZ),
    buses: Buses {
        spi: Some(SpiPort::new(routes::DISPLAY, SSD1327, SPI_10MHZ)),
        // Controllers, pins, participants and addresses are grouped in routing.rs.
        i2c: routes::I2C,
        serial: &[
            UartPort::new(routes::RADIO, RADIO),
            UartPort::new(routes::PARTICLES, PARTICLES),
        ],
    },
    reservations: Reservations::NONE,
    reset: ResetCircuit::POWER_ON_BACKED,
    climate: Some(Climate::WholePercent),
    gas: None,
    alternate_reader: false,
    particle_control: ParticleControl::Scheduled {
        recovery_low_ms: Some(1101),
    },
};
