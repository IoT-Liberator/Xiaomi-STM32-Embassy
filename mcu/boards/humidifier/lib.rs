//! Static STM32F0 board observations for the Smartmi Evaporative Humidifier 2.
//!
//! The CA4 0017 image shows the peripheral setup described here. The exact MCU,
//! package and electrical connections still require physical identification.
//! This crate contains no startup code, register writes or image metadata for
//! the purifier build tools.

#![no_std]
#![forbid(unsafe_code)]

#[macro_use]
#[path = "../board.rs"]
mod declaration;
#[macro_use]
#[path = "../stm32f0-wiring/probe.rs"]
mod probe;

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

macro_rules! components {
    (id: $id:expr, processor: $processor:expr, clocks: $clocks:expr,
        radio: $uart:expr, auxiliary: $aux:expr, i2c: [$first:expr, $second:expr]
        panel {
            gpio lsb_first { clock: $clock:ident, data: $data:ident, strobe: $strobe:ident unknown }
        }
        inputs {
            auxiliary_interrupt: $irq:ident association_unknown,
            counted_pulses: $pulses:ident,
        }
        outputs {
            sequenced: [$($pin:ident),+],
            toggled: $toggled:ident,
            audible_pwm: $tone:ident,
        }
    ) => {{
        let (climate_and_eeprom, auxiliary_i2c) = $crate::probe::split_buses($first, $second);
        $crate::Board {
            id: $id, processor: $processor, clocks: $clocks,
            radio_uart: $uart, auxiliary_uart: $aux,
            climate_and_eeprom, auxiliary_i2c,
            auxiliary_interrupt: stm32f0_wiring::Pin::named(stringify!($irq)),
            display: $crate::DisplayPins {
                clock: stm32f0_wiring::Pin::named(stringify!($clock)),
                data: stm32f0_wiring::Pin::named(stringify!($data)),
                strobe: stm32f0_wiring::Pin::named(stringify!($strobe)),
            },
            sequenced_outputs: [$(stm32f0_wiring::Pin::named(stringify!($pin))),+],
            toggled_output: stm32f0_wiring::Pin::named(stringify!($toggled)),
            pulse_input: stm32f0_wiring::Pin::named(stringify!($pulses)),
            audible_pwm: stm32f0_wiring::Pin::named(stringify!($tone)),
        }
    }};
}

mod ca4;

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
    fn passive_signal_groups_preserve_the_observed_pins() {
        use Pin::{Pa, Pb, Pc};
        let board = CA4_BOARD;
        assert_eq!(board.climate_and_eeprom.peripheral, None);
        assert_eq!(board.auxiliary_i2c.peripheral, None);
        assert_eq!(board.auxiliary_interrupt, Pc(13));
        assert_eq!(
            board.display,
            DisplayPins {
                clock: Pa(0),
                data: Pa(1),
                strobe: Pc(14)
            }
        );
        assert_eq!(board.sequenced_outputs, [Pb(12), Pb(13), Pb(14), Pb(15)]);
        assert_eq!(board.toggled_output, Pa(8));
        assert_eq!(board.pulse_input, Pa(11));
        assert_eq!(board.audible_pwm, Pb(5));
    }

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
