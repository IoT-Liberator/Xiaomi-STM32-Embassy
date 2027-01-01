//! Standing Fan 3 adds SHT3x transactions to I²C2 and a software display bus.
use super::{Board, Components, I2cBus, Pin, TIM3_CH3, TIM14_CH1, UartPins, wiring};
use appliance::Evidence::Confirmed;
use stm32f0_wiring::I2cRole::{Display, Eeprom, Sht3xProbe};

/// Traffic identifies an indicator transport. Channel assignments are unknown.
pub const ZA5_BOARD: Board = wiring(
    "provisional-za5",
    &Components {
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
            targets: &[Sht3xProbe.at(0x44), Sht3xProbe.at(0x45), Eeprom.at(0x50)],
        },
        // Software I²C to the indicator interface. Electrical limits are unknown.
        display_i2c: Confirmed(
            I2cBus {
                scl: Pin::Pa(0),
                sda: Pin::Pa(1),
                peripheral: None,
                targets: &[Display.at(0x23)],
            }
            .checked(),
        ),
        timer_outputs: &[TIM3_CH3, TIM14_CH1],
    },
);
