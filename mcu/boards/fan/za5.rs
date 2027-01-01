//! The two climate addresses are probes. The display controller remains unidentified.
board! {
    /// Smartmi Standing Fan 3.
    pub const ZA5_BOARD;
    id: "provisional-za5", revision: Unknown,
    processor: Inferred(STM32F0) {
        marking: Unknown, oscillator: Internal, frequency: 48 MHz,
    }
    serial {
        USART1 (tx: PB6, rx: PB7) radio pads Unknown transfer DmaObserved,
    }
    i2c {
        I2C2 (scl: PB10, sda: PB11) unknown [
            SHT3X_PROBE at 0x44,
            SHT3X_PROBE at 0x45,
            EEPROM at 0x50,
        ],
        gpio (scl: PA0, sda: PA1) unknown [ DISPLAY at 0x23 ],
    }
    inputs {
        analog: PA5 on ADC1 channel 5,
        capture: PA3 on TIM15 channel 2 observed_af 0,
    }
    outputs {
        oscillation: [PA9, PA10, PA11, PA12],
        unidentified: [
            PB0 on TIM3 channel 3 observed_af 1,
            PA7 on TIM14 channel 1 observed_af 4,
        ],
    }
}
