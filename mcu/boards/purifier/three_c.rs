//! Buses and processor shared by the two observed 3C assemblies.
//! The physical key order completes this schematic in mb4_board.rs
//! and mb4a_board.rs. Both revisions use the same pin roles below.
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
        radio_uart: segment_route!(uart 1 { tx: Pb(6), rx: Pb(7), baud: crate::devices::RADIO.baud }),
        particles: ParticleConnection::control_high_at_startup(
            segment_route!(uart 2 { tx: Pa(2), rx: Pa(3), baud: crate::devices::PARTICLES.baud }),
            Pa(8),
        ),
        // Independent polled clients need separate controllers; sharing requires arbitration.
        i2c: const {
            const DEVICES: &[bus_config::I2cDevice] = &[bind_i2c(EEPROM, 0x50)];
            &[segment_route!(i2c pulled_up 2 { scl: Pb(10), sda: Pb(11), devices: DEVICES })]
        },
        panel: Some(segment_route!(panel msb_first { clock: Pb(8), data: Pb(9) })),
        keys: active_low_keys_with_pullups(keys),
        door: DoorContact::pulled_up(Pb(12), OpenLevel::High),
        motor: MotorConnection::rising_feedback_no_pull(
            segment_route!(waveform {
                pin: Pb(0),
                timer: 3,
                channel: 3
            }),
            Pa(5),
        ),
        buzzer: segment_route!(waveform {
            pin: Pa(7),
            timer: 14,
            channel: 1
        }),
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
        // The DMA ring receives radio bytes independently of each cooperative pass.
        // See the SysTick and IWDG cutoff in ../../apps/purifier/src/runtime/segments/boot.rs.
        reservations: Reservations::NONE.with_radio_dma().with_motor_latch(),
        reset: ResetCircuit::POWER_ON,

        particle_control: ParticleControl::Fixed,
    }
}
