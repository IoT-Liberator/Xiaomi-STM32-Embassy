//! Buses and processor shared by the two observed 3C assemblies.
use super::*;
use processors::stm32f030::STM32F030C8 as CHIP;

use crate::boards::segment_pins::{
    DoorContact, MotorConnection, PanelBus, ParticleConnection,
    Pin::{Pa, Pb},
    SegmentPins, StandardI2c, TimerOutput, UartPins, active_low_keys_with_pullups,
};
use crate::devices::{EEPROM, bind_i2c};

pub(super) const fn pins(keys: [crate::boards::segment_pins::Pin; 2]) -> SegmentPins {
    SegmentPins {
        held_low: Some(Pb(2)),
        radio_uart: UartPins::on(1, Pb(6), Pb(7), crate::devices::RADIO.baud),
        particles: ParticleConnection::control_high_at_startup(
            UartPins::on(2, Pa(2), Pa(3), crate::devices::PARTICLES.baud),
            Pa(8),
        ),
        // Independent polled clients need separate controllers; sharing requires arbitration.
        i2c: const {
            const DEVICES: &[bus_config::I2cDevice] = &[bind_i2c(EEPROM, 0x50)];
            &[StandardI2c::pulled_up(2, Pb(10), Pb(11), DEVICES)]
        },
        panel: Some(PanelBus::gpio_msb_first(Pb(8), Pb(9))),
        keys: active_low_keys_with_pullups(keys),
        door: DoorContact::pulled_up(Pb(12), OpenLevel::High),
        motor: MotorConnection::rising_feedback_no_pull(
            TimerOutput::active_high_idle_low(Pb(0), 3, 3),
            Pa(5),
        ),
        buzzer: TimerOutput::active_high_idle_low(Pa(7), 14, 1),
        normal_boot_high: None,
    }
}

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
        contacts: Contacts {
            door: pins.door.open,
            lid: None,
        },
        buzzer: Buzzer::Gate,
        stages: Stages::None,
        indicators: &[],
        motor_timer: pins.motor.drive.timer,
        processor: &CHIP,
        clocks: CHIP.clocks.resolve(Oscillator::Internal, SYSTEM_CLOCK_HZ),
        buses,
        reservations: Reservations::NONE.with_radio_dma().with_motor_latch(),
        reset: ResetCircuit::POWER_ON,
        gas: None,

        particle_control: ParticleControl::Fixed,
    }
}
