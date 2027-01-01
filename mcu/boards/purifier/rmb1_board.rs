//! Xiaomi Smart Air Purifier 4 Lite · rmb1 (provisional). Wiring observed with application 0058.
use super::*;
use processors::stm32f030::STM32F030C8 as CHIP;

use crate::boards::segment_pins::{
    DoorContact, MotorConnection, PanelBus, ParticleConnection,
    Pin::{Pa, Pb, Pf},
    SegmentPins, StandardI2c, TimerOutput, UartPins, active_low_keys_with_pullups,
};
use crate::devices::{EEPROM, SHT4X, bind_i2c};

const PINS: SegmentPins = SegmentPins {
    held_low: None,
    radio_uart: UartPins::on(2, Pa(2), Pa(3), crate::devices::RADIO.baud),
    particles: ParticleConnection::uart_only(UartPins::on(
        1,
        Pa(9),
        Pa(10),
        crate::devices::PARTICLES.baud,
    )),
    // Independent polled clients need separate controllers; sharing requires arbitration.
    i2c: &[
        StandardI2c::pulled_up(1, Pb(8), Pb(9), &[bind_i2c(EEPROM, 0x50)]),
        StandardI2c::pulled_up_fixed_pads(2, Pf(6), Pf(7), &[bind_i2c(SHT4X, 0x44)]),
    ],
    panel: Some(PanelBus::gpio_lsb_first(Pb(7), Pb(11), Pb(10))),
    keys: active_low_keys_with_pullups([Pb(14), Pb(15)]),
    door: DoorContact::pulled_up(Pb(4), OpenLevel::High),
    motor: MotorConnection::rising_feedback_no_pull(
        TimerOutput::active_high_idle_low(Pa(4), 14, 1),
        Pa(6),
    ),
    buzzer: TimerOutput::active_high_idle_low(Pb(1), 3, 4),
    normal_boot_high: Some(Pa(11)),
};

const SYSTEM_CLOCK_HZ: u32 = 48 * MEGAHERTZ;

/// Xiaomi Smart Air Purifier 4 Lite assembly and bus topology.
pub const RMB1_BOARD: Board = Board {
    key: "rmb1",
    id: "rmb1 (provisional)",
    revision: Evidence::Unknown,
    marking: Evidence::Unknown,
    routing: Routing::Segment(&PINS),
    contacts: Contacts {
        door: PINS.door.open,
        lid: None,
    },
    buzzer: Buzzer::Gate,
    stages: Stages::None,
    indicators: &[],
    motor_timer: PINS.motor.drive.timer,
    processor: &CHIP,
    clocks: CHIP.clocks.resolve(Oscillator::Internal, SYSTEM_CLOCK_HZ),
    buses: segment_buses!(PINS),
    reservations: Reservations::NONE.with_radio_dma().with_motor_latch(),
    reset: ResetCircuit::POWER_ON,
    gas: None,

    particle_control: ParticleControl::Fixed,
};
