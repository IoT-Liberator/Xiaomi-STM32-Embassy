//! Evaporative Humidifier 2. Sensor addresses describe observed transactions.
board! {
    /// Smartmi Evaporative Humidifier 2. Actuator loads and interlocks unqualified.
    pub const CA4_BOARD;
    id: "provisional-ca4", revision: Unknown,
    processor: Inferred(STM32F0) {
        marking: Unknown, oscillator: Internal, frequency: 48 MHz,
    }
    serial {
        USART1 (tx: PA9, rx: PA10) radio pads Unknown,
        USART2 (tx: PA2, rx: PA3) unidentified pads Unknown baud 9_600 transfer DmaRx,
    }
    i2c {
        gpio (scl: PB10, sda: PB11) unknown [
            EEPROM at 0x50,
            HDC_PROBE at 0x40,
            SHT3X_PROBE at 0x44,
        ],
        gpio (scl: PB8, sda: PB9) unknown [ UNIDENTIFIED at 0x10 ],
    }
    panel {
        gpio lsb_first { clock: PA0, data: PA1, strobe: PC14 unknown }
    }
    inputs {
        auxiliary_interrupt: PC13 association_unknown,
        counted_pulses: PA11,
    }
    outputs {
        sequenced: [PB12, PB13, PB14, PB15],
        toggled: PA8,
        audible_pwm: PB5,
    }
}
