//! Static STM32F0 board observations for the Smartmi Evaporative Humidifier 2.
//!
//! The CA4 0017 image shows the peripheral setup described here. The exact MCU,
//! package and electrical connections still require physical identification.
//! This crate contains no startup code, register writes or image metadata for
//! the purifier build tools.

#![no_std]
#![forbid(unsafe_code)]

use smartmi_f0_board::{I2cBus, Pin, UartPins};
use smartmi_link::Model;

/// The three-wire, least-significant-bit first display connection.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DisplayPins {
    /// Serial clock.
    pub clock: Pin,
    /// Serial data.
    pub data: Pin,
    /// Strobe.
    pub strobe: Pin,
}

/// Board observations from CA4 0017.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Profile {
    /// Exact model identifier as represented on the radio link.
    pub model: Model,
    /// Stock MCU version represented by these observations.
    pub stock_version: &'static str,
    /// USART1 to the radio.
    pub radio_uart: UartPins,
    /// USART2 with receive DMA. The connected accessory is unknown.
    pub auxiliary_uart: UartPins,
    /// External storage at 0x50 and alternative climate transactions at 0x40 and 0x44.
    pub climate_and_eeprom: I2cBus,
    /// Separate bus with traffic to 0x10. The part at that address is unidentified.
    pub auxiliary_i2c: I2cBus,
    /// EXTI GPIO initialized along the auxiliary I²C path.
    pub auxiliary_interrupt: Pin,
    /// Display GPIOs. The controller part number is unconfirmed.
    pub display: DisplayPins,
}

/// Static profile for `zhimi.humidifier.ca4`.
pub const CA4: Profile = Profile {
    model: Model::Ca4,
    stock_version: "0017",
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
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usart1_and_usart2_have_distinct_pins_and_rates() {
        assert_eq!(
            CA4.radio_uart,
            UartPins {
                instance: 1,
                tx: Pin::Pa(9),
                rx: Pin::Pa(10),
                alternate_function: 1,
                baud: 115_200,
            }
        );
        assert_eq!(
            CA4.auxiliary_uart,
            UartPins {
                instance: 2,
                tx: Pin::Pa(2),
                rx: Pin::Pa(3),
                alternate_function: 1,
                baud: 9_600,
            }
        );
    }

    #[test]
    fn climate_transactions_are_on_a_different_bus_from_address_10() {
        assert_eq!(CA4.climate_and_eeprom.addresses, [0x50, 0x40, 0x44]);
        assert_eq!(CA4.auxiliary_i2c.addresses, [0x10]);
        assert_eq!(
            (CA4.climate_and_eeprom.scl, CA4.climate_and_eeprom.sda),
            (Pin::Pb(10), Pin::Pb(11))
        );
        assert_eq!(
            (CA4.auxiliary_i2c.scl, CA4.auxiliary_i2c.sda),
            (Pin::Pb(8), Pin::Pb(9))
        );
    }
}
