//! Standing Fan 3 adds SHT3x transactions to I²C2 and a software display bus.
use super::{Board, Components, I2cBus, Pin, TIM3_CH3, TIM14_CH1, wiring};
use appliance::Evidence::{Confirmed, Inferred};

const SHT3X: [u8; 2] = [0x44, 0x45];

/// Traffic identifies an indicator transport. Channel assignments are unknown.
pub const ZA5_BOARD: Board = wiring(
    "provisional-za5",
    &Components {
        primary_addresses: &[SHT3X[0], SHT3X[1], 0x50],
        sht3x_addresses: Inferred(&SHT3X),
        display_i2c: Confirmed(I2cBus {
            scl: Pin::Pa(0),
            sda: Pin::Pa(1),
            peripheral: None,
            addresses: &[0x23],
        }),
        timer_outputs: &[TIM3_CH3, TIM14_CH1],
    },
);
