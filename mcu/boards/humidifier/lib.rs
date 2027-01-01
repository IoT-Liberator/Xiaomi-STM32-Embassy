//! Static STM32F0 board observations for the Smartmi Evaporative Humidifier 2.
//!
//! The CA4 0017 image shows the peripheral setup described here. The exact MCU,
//! package and electrical connections still require physical identification.
//! This crate contains no startup code, register writes or image metadata for
//! the purifier build tools.

#![no_std]
#![forbid(unsafe_code)]

mod ca4;
pub use ca4::CA4_BOARD;
pub use stm32f0_wiring::UartTiming;
use stm32f0_wiring::{Clocks, I2cBus, Pin, UartPins};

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
pub struct Board {
    /// Provisional identifier pending PCB marking verification.
    pub id: &'static str,
    /// Compatible family inferred from peripheral accesses.
    pub processor: &'static str,
    /// Nominal rate from the observed internal oscillator and PLL setup.
    pub clocks: Clocks,
    /// USART1 to the radio.
    pub radio_uart: UartPins,
    /// USART2 with receive DMA. The connected accessory is unknown.
    pub auxiliary_uart: UartPins,
    /// Shared external storage and climate-probe bus.
    pub climate_and_eeprom: I2cBus,
    /// Separate bus to an unidentified target.
    pub auxiliary_i2c: I2cBus,
    /// EXTI GPIO initialized along the auxiliary I²C path.
    pub auxiliary_interrupt: Pin,
    /// Display GPIOs. The controller part number is unconfirmed.
    pub display: DisplayPins,
    /// Sequenced outputs without an identified electrical load.
    pub sequenced_outputs: [Pin; 4],
    /// Observed output transitions, polarity and role unknown.
    pub toggled_output: Pin,
    /// Pulse counting input. No physical scale is inferred.
    pub pulse_input: Pin,
    /// Audible PWM in the stock application.
    pub audible_pwm: Pin,
}

impl Board {
    /// Expected radio divider under the compatible STM32F0 clock model.
    pub const fn radio_timing(&self) -> UartTiming {
        stm32f0_wiring::uart_timing(self.clocks, self.radio_uart)
    }

    /// Expected auxiliary divider under the compatible STM32F0 clock model.
    pub const fn auxiliary_timing(&self) -> UartTiming {
        stm32f0_wiring::uart_timing(self.clocks, self.auxiliary_uart)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usart1_and_usart2_have_distinct_pins_and_rates() {
        assert_eq!(
            CA4_BOARD.radio_uart,
            UartPins {
                instance: 1,
                tx: Pin::Pa(9),
                rx: Pin::Pa(10),
                alternate_function: 1,
                baud: 115_200,
            }
        );
        assert_eq!(
            CA4_BOARD.auxiliary_uart,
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
        use stm32f0_wiring::I2cRole::{Eeprom, HdcProbe, Sht3xProbe, Unidentified};

        assert_eq!(
            CA4_BOARD.climate_and_eeprom.targets,
            [Eeprom.at(0x50), HdcProbe.at(0x40), Sht3xProbe.at(0x44)]
        );
        assert_eq!(CA4_BOARD.auxiliary_i2c.targets, [Unidentified.at(0x10)]);
        assert_eq!(
            (
                CA4_BOARD.climate_and_eeprom.scl,
                CA4_BOARD.climate_and_eeprom.sda
            ),
            (Pin::Pb(10), Pin::Pb(11))
        );
        assert_eq!(
            (CA4_BOARD.auxiliary_i2c.scl, CA4_BOARD.auxiliary_i2c.sda),
            (Pin::Pb(8), Pin::Pb(9))
        );
    }
}
