//! Standing Fan 2 and 2S share the observed USART1, I²C2 and timer routes.
//! The indicator bus and any climate sensor remain unidentified.
use super::{Board, Components, I2cBus, Pin, TIM3_CH3, TIM14_CH1, TimerChannel, UartPins, wiring};
use appliance::Evidence::Unknown;
use stm32f0_wiring::I2cRole::Eeprom;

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
    // Radio, 8N1 with stock DMA.
    radio_uart: UartPins {
        instance: 1,
        tx: Pin::Pb(6),
        rx: Pin::Pb(7),
        alternate_function: 0,
        baud: 115_200,
    },
    radio_uart_dma: true,
    // I²C2 AF1. Pull-ups and supported bus rates are unqualified.
    main_i2c: I2cBus {
        scl: Pin::Pb(10),
        sda: Pin::Pb(11),
        peripheral: Some((2, 1)),
        targets: &[Eeprom.at(0x50)],
    },
    display_i2c: Unknown,
    timer_outputs: OUTPUTS,
};

/// Standing Fan 2. Only the EEPROM address is known on I²C2.
pub const ZA3_BOARD: Board = wiring("provisional-za3", &PARTS);
/// Standing Fan 2S. Both MCU versions have matching pinmux observations.
pub const ZA4_BOARD: Board = wiring("provisional-za4", &PARTS);
