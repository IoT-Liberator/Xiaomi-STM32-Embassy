//! Evidence-backed pin and peripheral metadata for the Smartmi fan boards.
//!
//! The metadata describes MCU application images. It does not configure a
//! peripheral or select a concrete STM32F0 part.
#![no_std]
#![forbid(unsafe_code)]

use smartmi_link::Model;

use smartmi_f0_board::{I2cBus, Pin, UartPins};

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

/// Observations for one distinct product, including all inspected versions.
pub struct BoardProfile {
    model: Model,
    /// Stock MCU version identifiers represented by these observations.
    pub stock_versions: &'static [&'static str],
    /// MCU UART connection to the radio module.
    pub radio_uart: UartPins,
    /// The observed firmware configures radio USART DMA.
    pub radio_uart_dma: bool,
    /// EEPROM and any climate-sensor addresses on the primary bus.
    pub main_i2c: I2cBus,
    /// Known display bus, where identified.
    pub display_i2c: Option<I2cBus>,
    /// Observed ADC1 pin and channel. The external circuit is unconfirmed.
    pub adc_input: (Pin, u8),
    /// Pins driven by the oscillation sequence in stock firmware.
    pub oscillation_pins: [Pin; 4],
    /// Pinmux observations only, without an assignment to drive circuitry.
    pub timer_outputs: &'static [TimerChannel],
    /// Observed input capture. The electrical source and scale are unknown.
    pub timer_capture: TimerChannel,
}

impl BoardProfile {
    /// The full device identity used to select this profile.
    pub const fn model(&self) -> Model {
        self.model
    }
}

const RADIO_UART: UartPins = UartPins {
    instance: 1,
    tx: Pin::Pb(6),
    rx: Pin::Pb(7),
    alternate_function: 0,
    baud: 115_200,
};

const LEGACY_I2C: I2cBus = I2cBus {
    scl: Pin::Pb(10),
    sda: Pin::Pb(11),
    peripheral: Some((2, 1)),
    addresses: &[0x50],
};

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

const LEGACY_TIMER_OUTPUTS: &[TimerChannel] = &[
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

/// Smartmi fan za3, based on stock MCU application 0013.
pub const ZA3: BoardProfile = BoardProfile {
    model: Model::Za3,
    stock_versions: &["0013"],
    radio_uart: RADIO_UART,
    radio_uart_dma: true,
    main_i2c: LEGACY_I2C,
    display_i2c: None,
    adc_input: (Pin::Pa(5), 5),
    oscillation_pins: OSCILLATION_PINS,
    timer_outputs: LEGACY_TIMER_OUTPUTS,
    timer_capture: TIM15_CH2,
};

/// Smartmi fan za4, based on stock MCU applications 0013 and 0014.
pub const ZA4: BoardProfile = BoardProfile {
    model: Model::Za4,
    stock_versions: &["0013", "0014"],
    radio_uart: RADIO_UART,
    radio_uart_dma: true,
    main_i2c: LEGACY_I2C,
    display_i2c: None,
    adc_input: (Pin::Pa(5), 5),
    oscillation_pins: OSCILLATION_PINS,
    timer_outputs: LEGACY_TIMER_OUTPUTS,
    timer_capture: TIM15_CH2,
};

/// Smartmi fan za5, based on stock MCU applications 0018 and 0024.
pub const ZA5: BoardProfile = BoardProfile {
    model: Model::Za5,
    stock_versions: &["0018", "0024"],
    radio_uart: RADIO_UART,
    radio_uart_dma: true,
    main_i2c: I2cBus {
        addresses: &[0x44, 0x45, 0x50],
        ..LEGACY_I2C
    },
    display_i2c: Some(I2cBus {
        scl: Pin::Pa(0),
        sda: Pin::Pa(1),
        peripheral: None,
        addresses: &[0x23],
    }),
    adc_input: (Pin::Pa(5), 5),
    oscillation_pins: OSCILLATION_PINS,
    timer_outputs: &[TIM3_CH3, TIM14_CH1],
    timer_capture: TIM15_CH2,
};

#[cfg(test)]
mod tests {
    use super::*;
    use smartmi_link::Dialect;

    #[test]
    fn legacy_variants_have_independent_identity_and_version_evidence() {
        assert_eq!(ZA3.model(), Model::Za3);
        assert_eq!(ZA4.model(), Model::Za4);
        assert_eq!(ZA3.stock_versions, ["0013"]);
        assert_eq!(ZA4.stock_versions, ["0013", "0014"]);
        for profile in [ZA3, ZA4] {
            assert_eq!(profile.model().dialect(), Dialect::Legacy);
            assert_eq!(profile.main_i2c.addresses, [0x50]);
            assert_eq!(profile.display_i2c, None);
            assert_eq!(profile.timer_outputs.len(), 4);
        }
    }

    #[test]
    fn each_inspected_fan_has_a_dedicated_capture_input() {
        for profile in [ZA3, ZA4, ZA5] {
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
        assert_eq!(ZA5.model(), Model::Za5);
        assert_eq!(ZA5.stock_versions, ["0018", "0024"]);
        assert_eq!(ZA5.model().dialect(), Dialect::Numeric);
        assert_eq!(ZA5.main_i2c.addresses, [0x44, 0x45, 0x50]);
        assert_eq!(
            ZA5.display_i2c,
            Some(I2cBus {
                scl: Pin::Pa(0),
                sda: Pin::Pa(1),
                peripheral: None,
                addresses: &[0x23],
            }),
        );
        assert_eq!(ZA5.timer_outputs.len(), 2);
    }
}
