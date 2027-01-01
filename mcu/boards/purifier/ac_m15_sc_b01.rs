//! Xiaomi Smart Air Purifier 4 Pro · AC-M15-SC_B01. See ac_m15_sc_b01/routing.rs for bus and pin assignments.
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
include!("ac_m15_sc_b01/routing.rs");

/// Xiaomi Smart Air Purifier 4 Pro assembly and bus topology.
pub const AC_M15_SC_B01: Board = Board {
    key: "ac-m15-sc-b01",
    id: "AC-M15-SC_B01",
    revision: Evidence::Confirmed("1.5"),
    marking: Evidence::Confirmed("GD32F303RCT6"),
    routing: Routing::Hal(crate::Hardware::AcM15ScB01),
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
    clocks: CHIP.clocks.resolve(Oscillator::Internal, SYSTEM_CLOCK_HZ),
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
