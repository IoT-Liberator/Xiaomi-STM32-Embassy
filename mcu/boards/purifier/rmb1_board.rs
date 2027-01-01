//! Xiaomi Smart Air Purifier 4 Lite · rmb1 (provisional). Wiring observed with application 0058.
use super::*;
use processors::stm32f030::STM32F030C8 as CHIP;

use crate::boards::segment_pins::{
    I2cPads::OpenDrainWithInternalPullUps,
    PanelBus,
    Pin::{Pa, Pb, Pf},
    SegmentPins, StandardI2c, TimerOutput, UartPins,
};
use crate::devices::{EEPROM, SHT4X, bind_i2c};

const PINS: SegmentPins = SegmentPins {
    held_low: None,
    radio_uart: UartPins {
        baud: crate::devices::RADIO.baud,
        instance: 2,
        tx: Pa(2),
        rx: Pa(3),
        alternate_function: 1,
    },
    pms_uart: UartPins {
        instance: 1,
        tx: Pa(9),
        rx: Pa(10),
        alternate_function: 1,
        baud: crate::devices::PARTICLES.baud,
    },
    particle_enable: None,
    // Independent polled clients need separate controllers; sharing requires arbitration.
    i2c: &[
        StandardI2c {
            scl: Pb(8),
            sda: Pb(9),
            instance: 1,
            pin_mux: stm32f0_wiring::I2cPinMux::Alternate(1),
            pads: OpenDrainWithInternalPullUps,
            devices: &[bind_i2c(EEPROM, 0x50)],
        },
        StandardI2c {
            instance: 2,
            // The observed model uses PF6/PF7 with no alternate-function writes.
            pin_mux: stm32f0_wiring::I2cPinMux::Fixed,
            scl: Pf(6),
            sda: Pf(7),
            pads: OpenDrainWithInternalPullUps,
            devices: &[bind_i2c(SHT4X, 0x44)],
        },
    ],
    // GPIO display link. No hardware SPI controller drives this panel.
    // The strobe is active low.
    panel: Some(PanelBus {
        clock: Pb(7),
        data: Pb(11),
        strobe: Some(Pb(10)),
    }),
    keys: [Pb(14), Pb(15)],
    door: Pb(4),
    fg: Pa(6),
    fan_clock: TimerOutput {
        pin: Pa(4),
        alternate_function: 4,
        timer: 14,
        channel: 1,
    },
    buzzer: TimerOutput {
        pin: Pb(1),
        alternate_function: 1,
        timer: 3,
        channel: 4,
    },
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
    #[cfg(not(target_arch = "arm"))]
    host_routing: None,
    contacts: Contacts {
        door: OpenLevel::High,
        lid: None,
    },
    buzzer: Buzzer::Gate,
    stages: Stages::None,
    indicator_channels: (0, 0),
    motor_timer: PINS.fan_clock.timer,
    processor: &CHIP,
    clocks: CHIP.clocks.resolve(Oscillator::Internal, SYSTEM_CLOCK_HZ),
    buses: segment_buses!(PINS),
    reservations: Reservations::NONE.with_radio_dma().with_motor_latch(),
    reset: ResetCircuit::POWER_ON,
    gas: None,

    particle_control: ParticleControl::Fixed,
};
