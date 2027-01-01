//! Buses and processor shared by the two observed 3C assemblies.
use super::*;
// Device addresses and electrical limits live in mcu/crates/drivers/timing.rs.
// mcu/crates/bus-config/src resolves rates from those limits and this clock tree.
use crate::devices::*;
use bus_config::{I2cBus, UartPort};
use processors::stm32f030::STM32F030C8 as CHIP;

pub(super) const fn assembly(
    key: &'static str,
    id: &'static str,
    pins: &'static segment_pins::SegmentPins,
) -> Board {
    Board {
        key,
        id,
        revision: Evidence::Unknown,
        marking: Evidence::Unknown,
        routing: Routing::Segment(pins),
        processor: &CHIP,
        clocks: CHIP.clocks.resolve(Oscillator::Internal, 48_000_000),
        buses: BUSES,
        reservations: Reservations::NONE.with_radio_dma().with_motor_latch(),
        reset: ResetCircuit::POWER_ON,
        climate: None,
        gas: None,
        alternate_reader: false,
        particle_recovery_ms: None,
    }
}

const BUSES: Buses = Buses {
    spi: None,
    i2c: &[I2cBus::standard(2, &[EEPROM])],
    serial: &[UartPort::new(1, RADIO), UartPort::new(2, PARTICLES)],
};
