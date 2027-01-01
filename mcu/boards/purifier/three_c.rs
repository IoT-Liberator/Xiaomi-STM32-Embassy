//! Buses and processor shared by the two observed 3C assemblies.
use super::*;
// Device addresses and electrical limits live in mcu/crates/drivers/timing.rs.
// mcu/crates/bus-config/src resolves rates from those limits and this clock tree.
use processors::stm32f030::STM32F030C8 as CHIP;

const SYSTEM_CLOCK_HZ: u32 = 48 * MEGAHERTZ;

pub(super) const fn assembly(
    key: &'static str,
    id: &'static str,
    pins: &'static segment_pins::SegmentPins,
    buses: Buses,
) -> Board {
    Board {
        key,
        id,
        revision: Evidence::Unknown,
        marking: Evidence::Unknown,
        routing: Routing::Segment(pins),
        #[cfg(not(target_arch = "arm"))]
        host_routing: None,
        contacts: Contacts {
            door: OpenLevel::High,
            lid: None,
        },
        buzzer: Buzzer::Gate,
        stages: Stages::None,
        indicator_channels: (0, 0),
        motor_timer: pins.fan_clock.timer,
        processor: &CHIP,
        clocks: CHIP.clocks.resolve(Oscillator::Internal, SYSTEM_CLOCK_HZ),
        buses,
        reservations: Reservations::NONE.with_radio_dma().with_motor_latch(),
        reset: ResetCircuit::POWER_ON,
        climate: None,
        gas: None,
        alternate_reader: false,
        particle_control: ParticleControl::Fixed,
    }
}
