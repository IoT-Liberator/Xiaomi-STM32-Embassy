//! The shared observations establish neither a common PCB nor identical fitted parts.
board! {
    revisions {
        /// Smartmi Standing Fan 2.
        pub const ZA3_BOARD;
        id: "provisional-za3", revision: Unknown,
        /// Smartmi Standing Fan 2S.
        pub const ZA4_BOARD;
        id: "provisional-za4", revision: Unknown,
    }
    processor: Inferred(STM32F0) {
        marking: Unknown, oscillator: Internal, frequency: 48 MHz,
    }
    serial {
        USART1 (tx: PB6, rx: PB7) radio pads Unknown transfer DmaObserved,
    }
    i2c {
        I2C2 (scl: PB10, sda: PB11) unknown [ EEPROM at 0x50 ],
    }
    panel { Unknown }
    inputs {
        analog: PA5 on ADC1 channel 5,
        capture: PA3 on TIM15 channel 2 observed_af 0,
    }
    outputs {
        oscillation: [PA9, PA10, PA11, PA12],
        unidentified: [
            PB0 on TIM3 channel 3 observed_af 1,
            PA7 on TIM14 channel 1 observed_af 4,
            PB8 on TIM16 channel 1 observed_af 2,
            PB9 on TIM17 channel 1 observed_af 2,
        ],
    }
}
