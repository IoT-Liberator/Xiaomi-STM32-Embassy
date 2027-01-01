//! Evaporative Humidifier 2. Signals are MCU-relative.
use super::{Board, DisplayPins, I2cBus, Pin, UartPins};
use stm32f0_wiring::internal_clock;

/// Provisional board map. The actuator drive, interlocks and display controller
/// remain unqualified.
pub const CA4_BOARD: Board = Board {
    id: "provisional-ca4",
    processor: "STM32F0-compatible Cortex-M0 (inferred)",
    clocks: internal_clock(48_000_000),
    radio_uart: UartPins {
        instance: 1,
        tx: Pin::Pa(9),
        rx: Pin::Pa(10),
        alternate_function: 1,
        baud: 115_200,
    },
    auxiliary_uart: UartPins {
        instance: 2,
        tx: Pin::Pa(2),
        rx: Pin::Pa(3),
        alternate_function: 1,
        baud: 9_600,
    },
    climate_and_eeprom: I2cBus {
        scl: Pin::Pb(10),
        sda: Pin::Pb(11),
        peripheral: None,
        addresses: &[0x50, 0x40, 0x44],
    },
    auxiliary_i2c: I2cBus {
        scl: Pin::Pb(8),
        sda: Pin::Pb(9),
        peripheral: None,
        addresses: &[0x10],
    },
    auxiliary_interrupt: Pin::Pc(13),
    display: DisplayPins {
        clock: Pin::Pa(0),
        data: Pin::Pa(1),
        strobe: Pin::Pc(14),
    },
    sequenced_outputs: [Pin::Pb(12), Pin::Pb(13), Pin::Pb(14), Pin::Pb(15)],
    toggled_output: Pin::Pa(8),
    pulse_input: Pin::Pa(11),
    audible_pwm: Pin::Pb(5),
};
