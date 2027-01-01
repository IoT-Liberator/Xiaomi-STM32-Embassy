//! Xiaomi Smart Air Purifier 4 Lite · rmb1 (provisional). See rmb1_board/pins.rs for physical pin assignments.
mod pins;
use super::*;
// Device addresses and electrical limits live in mcu/crates/drivers/timing.rs.
// mcu/crates/bus-config/src resolves rates from those limits and this clock tree.
use processors::stm32f030::STM32F030C8 as CHIP;

const SYSTEM_CLOCK_HZ: u32 = 48 * MEGAHERTZ;

/// Xiaomi Smart Air Purifier 4 Lite assembly and bus topology.
pub const RMB1_BOARD: Board = Board {
    key: "rmb1",
    id: "rmb1 (provisional)",
    revision: Evidence::Unknown,
    marking: Evidence::Unknown,
    routing: Routing::Segment(&pins::PINS),
    #[cfg(not(target_arch = "arm"))]
    host_routing: None,
    contacts: Contacts {
        door: OpenLevel::High,
        lid: None,
    },
    buzzer: Buzzer::Gate,
    stages: Stages::None,
    indicator_channels: (0, 0),
    motor_timer: pins::PINS.fan_clock.timer,
    processor: &CHIP,
    clocks: CHIP.clocks.resolve(Oscillator::Internal, SYSTEM_CLOCK_HZ),
    buses: segment_buses!(pins::PINS),
    reservations: Reservations::NONE.with_radio_dma().with_motor_latch(),
    reset: ResetCircuit::POWER_ON,
    climate: Some(Climate::WholePercent),
    gas: None,
    alternate_reader: false,
    particle_control: ParticleControl::Fixed,
};
