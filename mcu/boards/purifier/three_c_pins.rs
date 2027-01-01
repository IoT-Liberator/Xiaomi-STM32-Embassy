//! Common 3C wiring. The revision specifies the input order.
use crate::boards::segment_pins::{
    I2cBus, PanelBus,
    Pin::{Pa, Pb},
    SegmentPins, TimerOutput, USART2_PA2_PA3, UartPins,
};

pub const fn pins(keys: [crate::boards::segment_pins::Pin; 2]) -> SegmentPins {
    SegmentPins {
        pulses_per_rev: 15,
        particle_enable: Some(Pa(8)),
        held_low: Some(Pb(2)),
        radio_uart: UartPins {
            instance: 1,
            tx: Pb(6),
            rx: Pb(7),
            alternate_function: 0,
            baud: crate::devices::RADIO.baud,
        },
        pms_uart: USART2_PA2_PA3,
        eeprom: I2cBus {
            scl: Pb(10),
            sda: Pb(11),
            peripheral: Some((2, 1)),
            addresses: &[crate::devices::EEPROM.address],
        },
        climate: None,
        panel: PanelBus {
            clock: Pb(8),
            data: Pb(9),
            strobe: None,
        },
        keys,
        door: Pb(12),
        fg: Pa(5),
        fan_clock: TimerOutput {
            pin: Pb(0),
            alternate_function: 1,
            timer: 3,
            channel: 3,
        },
        buzzer: TimerOutput {
            pin: Pa(7),
            alternate_function: 4,
            timer: 14,
            channel: 1,
        },
        normal_boot_high: None,
    }
}
