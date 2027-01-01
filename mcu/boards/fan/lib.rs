//! Evidence-backed pin and peripheral metadata for the Smartmi fan boards.
//!
//! The metadata describes MCU application images. It does not configure a
//! peripheral or select a concrete STM32F0 part.
#![no_std]
#![forbid(unsafe_code)]

#[macro_use]
#[path = "../board.rs"]
mod declaration;
#[macro_use]
#[path = "../stm32f0-wiring/probe.rs"]
mod probe;

use appliance::Evidence;
pub use za3_za4::{ZA3_BOARD, ZA4_BOARD};
pub use za5::ZA5_BOARD;

pub use stm32f0_wiring::I2cRole;
pub use stm32f0_wiring::UartTiming;
use stm32f0_wiring::{Clocks, I2cBus, Pin, UartPins};

/// An observed timer channel and its GPIO alternate function.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TimerChannel {
    /// GPIO selection.
    pub pin: Pin,
    /// Pin alternate function.
    pub alternate_function: u8,
    /// Timer peripheral number.
    pub timer: u8,
    /// Timer channel number.
    pub channel: u8,
}

/// Electrical observations. Matching routes do not establish PCB interchangeability.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Board {
    /// Provisional board identifier.
    pub id: &'static str,
    /// Family inferred from peripheral accesses.
    pub processor: &'static str,
    /// Nominal rate from the observed internal oscillator and PLL setup.
    pub clocks: Clocks,
    /// MCU UART connection to the radio module.
    pub radio_uart: UartPins,
    /// The observed firmware configures radio USART DMA.
    pub radio_uart_dma: bool,
    /// EEPROM and any climate-sensor addresses on the primary bus.
    pub main_i2c: I2cBus,
    /// Known display bus, where identified.
    pub display_i2c: Evidence<I2cBus>,
    /// Observed ADC1 pin and channel. The external circuit is unconfirmed.
    pub adc_input: (Pin, u8),
    /// Pins driven by the oscillation sequence in stock firmware.
    pub oscillation_pins: [Pin; 4],
    /// Pinmux observations only, without an assignment to drive circuitry.
    pub timer_outputs: &'static [TimerChannel],
    /// Observed input capture. The electrical source and scale are unknown.
    pub timer_capture: TimerChannel,
}

impl TimerChannel {
    const fn observed(pin: &str, timer: &str, channel: u8, alternate_function: u8) -> Self {
        Self {
            pin: Pin::named(pin),
            timer: stm32f0_wiring::timer_instance(timer),
            channel,
            alternate_function,
        }
    }
}

macro_rules! components {
    (id: $id:expr, processor: $processor:expr, clocks: $clocks:expr,
        radio: $uart:expr, transfer: DmaObserved,
        i2c: [$first:expr $(, $second:expr)?]
        $(panel { $unknown:ident })?
        inputs {
            analog: $adc:ident on ADC1 channel $channel:literal,
            capture: $pin:ident on $timer:ident channel $ch:literal observed_af $af:literal,
        }
        outputs {
            oscillation: [$($output:ident),+],
            unidentified: [$($pad:ident on $tim:ident channel $index:literal observed_af $mux:literal,)+],
        }
    ) => {{
        let (main_i2c, display_i2c) = components!(@buses $first; $($unknown)? $($second)?);
        $crate::Board {
            id: $id, processor: $processor, clocks: $clocks,
            radio_uart: $uart, radio_uart_dma: true,
            main_i2c, display_i2c,
            adc_input: (stm32f0_wiring::Pin::named(stringify!($adc)), $channel),
            oscillation_pins: [$(stm32f0_wiring::Pin::named(stringify!($output))),+],
            timer_outputs: const { &[$($crate::TimerChannel::observed(
                stringify!($pad), stringify!($tim), $index, $mux,
            )),+] },
            timer_capture: $crate::TimerChannel::observed(stringify!($pin), stringify!($timer), $ch, $af),
        }
    }};
    (@buses $main:expr; Unknown) => { ($main, appliance::Evidence::Unknown) };
    (@buses $a:expr; $b:expr) => {{
        let (main, display) = $crate::probe::split_buses($a, $b);
        (main, appliance::Evidence::Confirmed(display))
    }};
}

mod za3_za4;
mod za5;

impl Board {
    /// Expected radio divider under the compatible STM32F0 clock model.
    pub const fn radio_timing(&self) -> UartTiming {
        stm32f0_wiring::uart_timing(self.clocks, self.radio_uart)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_probe_can_move_the_radio_without_reassigning_the_two_i2c_buses() {
        board! {
            pub const TEST_BOARD;
            id: "synthetic", revision: Unknown,
            processor: Inferred(STM32F0) {
                marking: Unknown, oscillator: Internal, frequency: 24 MHz,
            }
            serial {
                USART2 (tx: PA14, rx: PA15) radio pads Unknown transfer DmaObserved,
            }
            i2c {
                gpio (scl: PA0, sda: PA1) unknown [ DISPLAY at 0x23 ],
                I2C2 (scl: PB10, sda: PB11) unknown [ EEPROM at 0x50 ],
            }
            inputs {
                analog: PA5 on ADC1 channel 5,
                capture: PA3 on TIM15 channel 2 observed_af 0,
            }
            outputs {
                oscillation: [PA9, PA10, PA11, PA12],
                unidentified: [PB0 on TIM3 channel 3 observed_af 1,],
            }
        }
        assert_eq!(TEST_BOARD.radio_uart.instance, 2);
        assert_eq!(TEST_BOARD.radio_uart.alternate_function, 1);
        assert_eq!(TEST_BOARD.radio_timing().brr, 208);
        assert_eq!(TEST_BOARD.main_i2c.peripheral, Some((2, 1)));
        assert_eq!(TEST_BOARD.main_i2c.targets, [I2cRole::Eeprom.at(0x50)]);
        assert_eq!(
            TEST_BOARD.display_i2c.value().unwrap().targets,
            [I2cRole::Display.at(0x23)]
        );
    }

    #[test]
    fn observed_pinmux_keeps_the_input_and_unassigned_outputs_distinct() {
        for board in [ZA3_BOARD, ZA4_BOARD, ZA5_BOARD] {
            assert_eq!(board.adc_input, (Pin::Pa(5), 5));
            assert_eq!(
                board.oscillation_pins,
                [Pin::Pa(9), Pin::Pa(10), Pin::Pa(11), Pin::Pa(12)]
            );
            assert_eq!(
                (board.radio_uart.tx, board.radio_uart.rx),
                (Pin::Pb(6), Pin::Pb(7))
            );
            assert!(board.radio_uart_dma);
            assert_eq!(board.radio_uart.alternate_function, 0);
            assert_eq!(
                (board.main_i2c.scl, board.main_i2c.sda),
                (Pin::Pb(10), Pin::Pb(11))
            );
            assert_eq!(board.main_i2c.peripheral, Some((2, 1)));
            let muxes = [
                (Pin::Pb(0), 3, 3, 1),
                (Pin::Pa(7), 14, 1, 4),
                (Pin::Pb(8), 16, 1, 2),
                (Pin::Pb(9), 17, 1, 2),
            ];
            for (route, expected) in board.timer_outputs.iter().zip(muxes) {
                assert_eq!(
                    (
                        route.pin,
                        route.timer,
                        route.channel,
                        route.alternate_function
                    ),
                    expected
                );
            }
        }
    }

    #[test]
    fn matching_observations_do_not_identify_a_shared_pcb() {
        assert_ne!(ZA3_BOARD.id, ZA4_BOARD.id);
        for board in [ZA3_BOARD, ZA4_BOARD] {
            assert_eq!(board.main_i2c.targets, [I2cRole::Eeprom.at(0x50)]);
            assert_eq!(board.display_i2c, Evidence::Unknown);
            assert_eq!(
                board.main_i2c.addresses_for(I2cRole::Sht3xProbe).next(),
                None
            );
            assert_eq!(board.timer_outputs.len(), 4);
        }
    }

    #[test]
    fn each_inspected_fan_has_a_dedicated_capture_input() {
        for profile in [ZA3_BOARD, ZA4_BOARD, ZA5_BOARD] {
            let capture = profile.timer_capture;
            assert_eq!((capture.pin, capture.alternate_function), (Pin::Pa(3), 0));
            assert_eq!((capture.timer, capture.channel), (15, 2));
            assert!(
                profile
                    .timer_outputs
                    .iter()
                    .all(|other| other.pin != capture.pin)
            );
        }
    }

    #[test]
    fn za5_has_its_own_display_and_timer_pinmux_observations() {
        assert!(
            ZA5_BOARD
                .main_i2c
                .addresses_for(I2cRole::Sht3xProbe)
                .eq([0x44, 0x45])
        );
        assert!(ZA5_BOARD.main_i2c.addresses_for(I2cRole::Eeprom).eq([0x50]));
        let display = ZA5_BOARD.display_i2c.value().unwrap();
        assert_eq!((display.scl, display.sda), (Pin::Pa(0), Pin::Pa(1)));
        assert_eq!(display.peripheral, None);
        assert!(display.addresses_for(I2cRole::Display).eq([0x23]));
        assert_eq!(ZA5_BOARD.timer_outputs.len(), 2);
    }
}
