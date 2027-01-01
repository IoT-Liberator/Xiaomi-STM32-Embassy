//! Mi Air Purifier 3H · AC-M6-B01. See ac_m6_b01/routing.rs for bus and pin assignments.
//! The 16 MHz crystal is inferred from the original clock setup.
//! `cargo xtask inspect --product mb3` reports the resolved SPI2 rate,
//! divider and limiting constraint for this SSD1327. See the worked example
//! in docs/architecture/clock-tree.md for the panel voltage assumption.
//! Pulse length includes one extra millisecond for timestamp truncation.
use super::*;
// SPI2 takes APB1 from mcu/crates/bus-config/src/clock.rs. SpiPort::resolve
// in spi.rs divides it to satisfy both the SSD1327 limits in crates/drivers/timing.rs
// and the pad limit in processors/stm32f412/mod.rs. The HAL applies the result
// in purifier-boards/src/drivers/io.rs (spi_config).
use crate::devices::*;
use bus_config::SpiPort;
use bus_config::{I2cBus, UartPort};
use processors::stm32f412::SPI_VERY_HIGH;
use processors::stm32f412::STM32F412RE as CHIP;

const SYSTEM_CLOCK_HZ: u32 = 56 * MEGAHERTZ;
include!("ac_m6_b01/routing.rs");

/// Mi Air Purifier 3H assembly and bus topology.
pub const AC_M6_B01: Board = Board {
    key: "ac-m6-b01",
    id: "AC-M6-B01",
    revision: Evidence::Confirmed("REV 3-XR"),
    marking: Evidence::Confirmed("STM32F412RET6"),
    routing: Routing::Hal(crate::Hardware::AcM6B01),
    #[cfg(not(target_arch = "arm"))]
    host_routing: Some(routes::HOST),
    contacts: Contacts {
        door: OpenLevel::High,
        lid: None,
    },
    buzzer: Buzzer::Gate,
    stages: Stages::None,
    indicator_channels: (3, 0),
    motor_timer: routes::MOTOR_TIMER,
    processor: &CHIP,
    clocks: CHIP
        .clocks
        .resolve(Oscillator::Crystal(16 * MEGAHERTZ), SYSTEM_CLOCK_HZ)
        .with_rtc(),
    buses: Buses {
        // At 56 MHz, SPI2 gets 28 MHz from APB1. The 220 ns panel cycle
        // rules out /4. The fastest usable clock is 3.5 MHz at /8.
        spi: Some(SpiPort::new(routes::DISPLAY, SSD1327, SPI_VERY_HIGH)),
        i2c: &[
            // I²C1 connects the FT24C64A, an SHT3x-compatible sensor and a
            // reader whose version response matches the CLRC663 family.
            I2cBus::standard(routes::storage, &[EEPROM, SHT3X, RFID]),
            // I²C3 serves the touch controller alone.
            I2cBus::standard(routes::touch, &[TOUCH]),
        ],
        serial: &[
            UartPort::new(routes::RADIO, RADIO),
            UartPort::new(routes::PARTICLES, PARTICLES),
        ],
    },
    reservations: Reservations::NONE,
    reset: ResetCircuit::POWER_AND_BROWNOUT,
    climate: Some(Climate::Periodic),
    gas: None,
    alternate_reader: false,
    particle_control: ParticleControl::RecoveryOnly { low_ms: 1001 },
};
