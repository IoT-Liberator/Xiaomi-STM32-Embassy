//! Evidence-backed pin and peripheral metadata for the Smartmi fan boards.
//!
//! The metadata describes MCU application images. It does not configure a
//! peripheral or select a concrete STM32F0 part.
#![no_std]
#![forbid(unsafe_code)]

mod za3_za4;
mod za5;
use appliance::Evidence;
pub use za3_za4::{ZA3_BOARD, ZA4_BOARD};
pub use za5::ZA5_BOARD;

pub use stm32f0_wiring::I2cRole;
pub use stm32f0_wiring::UartTiming;
use stm32f0_wiring::{Clocks, I2cBus, Pin, UartPins, internal_clock};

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

const OSCILLATION_PINS: [Pin; 4] = [Pin::Pa(9), Pin::Pa(10), Pin::Pa(11), Pin::Pa(12)];

const TIM3_CH3: TimerChannel = TimerChannel {
    pin: Pin::Pb(0),
    alternate_function: 1,
    timer: 3,
    channel: 3,
};
const TIM14_CH1: TimerChannel = TimerChannel {
    pin: Pin::Pa(7),
    alternate_function: 4,
    timer: 14,
    channel: 1,
};

const TIM15_CH2: TimerChannel = TimerChannel {
    pin: Pin::Pa(3),
    alternate_function: 0,
    timer: 15,
    channel: 2,
};

/// Components that differ between the observed fan layouts.
struct Components {
    radio_uart: UartPins,
    radio_uart_dma: bool,
    main_i2c: I2cBus,
    display_i2c: Evidence<I2cBus>,
    timer_outputs: &'static [TimerChannel],
}

/// Connections common to the three observed boards.
const fn wiring(id: &'static str, parts: &Components) -> Board {
    Board {
        id,
        processor: "STM32F0-compatible Cortex-M0 (inferred)",
        clocks: internal_clock(48_000_000),
        radio_uart: parts.radio_uart.checked(),
        radio_uart_dma: parts.radio_uart_dma,
        main_i2c: parts.main_i2c.checked(),
        display_i2c: parts.display_i2c,
        adc_input: (Pin::Pa(5), 5),
        oscillation_pins: OSCILLATION_PINS,
        timer_outputs: parts.timer_outputs,
        timer_capture: TIM15_CH2,
    }
}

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
