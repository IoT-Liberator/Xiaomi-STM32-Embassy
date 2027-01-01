//! Xiaomi Smart Air Purifier Elite · meb1 (provisional). See meb1_board/routing.rs for bus and pin assignments.
use super::*;
// Device addresses and electrical limits live in mcu/crates/drivers/timing.rs.
// See mcu/crates/bus-config/src/clock.rs for clock selection and spi.rs
// for the display divider. GPIO and peripheral assignments are in routing.rs.
use crate::devices::*;
use bus_config::SpiPort;
use bus_config::{I2cBus, UartPort};
use processors::stm32f412::SPI_HIGH;
use processors::stm32f412::STM32F412RE as CHIP;

const SYSTEM_CLOCK_HZ: u32 = 72 * MEGAHERTZ;
include!("meb1_board/routing.rs");

/// Xiaomi Smart Air Purifier Elite assembly and bus topology.
pub const MEB1_BOARD: Board = Board {
    key: "meb1",
    id: "meb1 (provisional)",
    revision: Evidence::Unknown,
    marking: Evidence::Unknown,
    routing: Routing::Hal(crate::Hardware::Meb1Board),
    #[cfg(not(target_arch = "arm"))]
    host_routing: Some(routes::HOST),
    contacts: Contacts {
        door: OpenLevel::High,
        lid: None,
    },
    buzzer: Buzzer::Chime,
    stages: Stages::PlasmaAndUv,
    indicator_channels: (3, 2),
    motor_timer: routes::MOTOR_TIMER,
    processor: &CHIP,
    clocks: CHIP.clocks.resolve(Oscillator::Internal, SYSTEM_CLOCK_HZ),
    buses: Buses {
        spi: Some(SpiPort::new(routes::DISPLAY, SSD1327, SPI_HIGH)),
        i2c: &[
            I2cBus::fast(routes::storage, &[EEPROM, RFID]),
            I2cBus::standard(routes::climate, &[SHT4X, CKS05T, GAS_PROBE]),
        ],
        serial: &[
            UartPort::new(routes::RADIO, RADIO),
            UartPort::new(routes::PARTICLES, PARTICLES),
        ],
    },
    reservations: Reservations::NONE,
    reset: ResetCircuit::POWER_ON_BACKED,
    climate: Some(Climate::MilliUnits),
    gas: Some(GasPort::Optional),
    alternate_reader: true,
    particle_control: ParticleControl::Scheduled {
        recovery_low_ms: None,
    },
};
