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
    radio_uart: segment_route!(uart 2 { tx: Pa(2), rx: Pa(3), baud: crate::devices::RADIO.baud }),
    particles: ParticleConnection::uart_only(
        segment_route!(uart 1 { tx: Pa(9), rx: Pa(10), baud: crate::devices::PARTICLES.baud }),
    ),
    // Independent polled clients need separate controllers; sharing requires arbitration.
    i2c: &[
        segment_route!(i2c pulled_up 1 { scl: Pb(8), sda: Pb(9), devices: &[bind_i2c(EEPROM, 0x50)] }),
        segment_route!(i2c pulled_up_fixed_pads 2 {
            scl: Pf(6), sda: Pf(7), devices: &[bind_i2c(SHT4X, 0x44)], conversion: WholePercent
        }),
    ],
    panel: Some(segment_route!(panel lsb_first { clock: Pb(7), data: Pb(11), strobe: Pb(10) })),
    keys: {
        let power = Pb(14);
        let mode_with_display_wake = Pb(15);
        active_low_keys_with_pullups([power, mode_with_display_wake])
    },
    door: DoorContact::pulled_up(Pb(4), OpenLevel::High),
    motor: MotorConnection::rising_feedback_no_pull(
        segment_route!(waveform {
            pin: Pa(4),
            timer: 14,
            channel: 1
        }),
        Pa(6),
    ),
    buzzer: segment_route!(waveform {
        pin: Pb(1),
        timer: 3,
        channel: 4
    }),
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
    // The DMA ring receives radio bytes independently of each cooperative pass.
    // See the SysTick and IWDG cutoff in ../../apps/purifier/src/runtime/segments/boot.rs.
    reservations: Reservations::NONE.with_radio_dma().with_motor_latch(),
    reset: ResetCircuit::POWER_ON,

    particle_control: ParticleControl::Fixed,
};
