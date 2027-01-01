//! Xiaomi 4 Lite (rmb1) routing observed with stock MCU application 0058.

use crate::boards::segment_pins::{
    ClimateBus, I2cBus, PanelBus,
    Pin::{Pa, Pb, Pf},
    SegmentPins, TimerOutput, USART2_PA2_PA3, UartPins,
};

pub const PINS: SegmentPins = SegmentPins {
    pulses_per_rev: 15,
    particle_enable: None,
    held_low: None,
    radio_uart: UartPins {
        baud: crate::devices::RADIO.baud,
        ..USART2_PA2_PA3
    },
    pms_uart: UartPins {
        instance: 1,
        tx: Pa(9),
        rx: Pa(10),
        alternate_function: 1,
        baud: crate::devices::PARTICLES.baud,
    },
    eeprom: I2cBus {
        scl: Pb(8),
        sda: Pb(9),
        peripheral: Some((1, 1)),
        addresses: &[crate::devices::EEPROM.address],
    },
    climate: Some(ClimateBus {
        instance: 2,
        // The observed model uses PF6/PF7 with no alternate-function writes.
        pin_mux: stm32f0_wiring::I2cPinMux::Fixed,
        scl: Pf(6),
        sda: Pf(7),
        address: crate::devices::SHT4X.address,
    }),
    panel: PanelBus {
        clock: Pb(7),
        data: Pb(11),
        strobe: Some(Pb(10)),
    },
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
