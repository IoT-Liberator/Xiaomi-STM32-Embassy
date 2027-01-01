//! Standing Fan 2 and 2S share the observed USART1, I²C2 and timer routes.
//! The indicator bus and any climate sensor remain unidentified.
use super::{Board, Components, Pin, TIM3_CH3, TIM14_CH1, TimerChannel, wiring};
use appliance::Evidence::Unknown;

const OUTPUTS: &[TimerChannel] = &[
    TIM3_CH3,
    TIM14_CH1,
    TimerChannel {
        pin: Pin::Pb(8),
        alternate_function: 2,
        timer: 16,
        channel: 1,
    },
    TimerChannel {
        pin: Pin::Pb(9),
        alternate_function: 2,
        timer: 17,
        channel: 1,
    },
];

const PARTS: Components = Components {
    primary_addresses: &[0x50],
    sht3x_addresses: Unknown,
    display_i2c: Unknown,
    timer_outputs: OUTPUTS,
};

/// Standing Fan 2. Only the EEPROM address is known on I²C2.
pub const ZA3_BOARD: Board = wiring("provisional-za3", &PARTS);
/// Standing Fan 2S. Both MCU versions have matching pinmux observations.
pub const ZA4_BOARD: Board = wiring("provisional-za4", &PARTS);
