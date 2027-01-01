// The provisional wiring ID is the product suffix. The PCB marking is unknown.
board! {
    /// Smartmi Air Purifier assembly and bus topology.
    pub const ZA1_BOARD;
    key: "za1", id: "za1 (provisional)", revision: Unknown,
    processor: gd32f30x::GD32F30X_RE {
        marking: Unknown,
        oscillator: Internal, frequency: 120 MHz,
        rtc: Disabled, reset: POWER_ON_BACKED, retention: BackupRegisters,
    }
    motor {
        drive: PA1 on TIM2 channel 2 ActiveHigh slew Low,
        feedback: PA0 Falling no_pull,
        cutoff: hardware_gate on TIM4,
    }
    spi {
        SPI2 (sck: PB13, mosi: PB15) pads SPI_10MHZ;
        display SSD1320 {
            cs: PB12 active_low initial High,
            dc: PB14 command_low initial Low,
            reset: PC6 active_low initial Low,
            geometry: (128, 96), sequence: Clear, reset_ms: (10, 20),
        }
        transfer DmaTx
    }
    serial 8N1 idle High {
        USART2 (tx: PA2, rx: PA3) radio pads Tx2MHzRxFloating,
        UART4 (tx: PC10, rx: PC11) particle_sensor pads Tx50MHzRxFloating {
            control: PA15 initial Low BeforeI2c scheduled_high,
        },
        USART1 (tx: PA9, rx: PA10) GESTURES pads Tx50MHzRxFloating,
    }
    i2c {
        I2C1 (scl: PB6, sda: PB7) standard slew Low internal_pullups false [
            EEPROM at 0x50,
            RFID at 0x28 { reset: PB8 initial Low probe Clrc663ResetHigh AfterDisplayPins },
        ],
        I2C2 (scl: PB10, sda: PB11) standard slew Low internal_pullups false [
            SHT3X at 0x44,
            SGP30 at 0x58,
        ],
    }
    interlocks {
        door: PB4 open High pull None,
    }
    buttons {
        primary: PC7 ActiveHigh pull None,
        secondary: PC15 ActiveLow pull None,
    }
    indicators ActiveHigh idle Low initial Off {
        (carrier_hz: 1000, resolution: Exact(1000), duty: Period) {
            TIM3 {
                air_primary: PA6 channel 1,
                air_secondary: PA7 channel 2,
                air_tertiary: PB0 channel 3,
                key_primary: PB1 channel 4,
            }
        }
    }
    buzzer {
        output: PC8 on TIM8 channel 3 Sequenced ActiveHigh idle Low initial Silent,
    }
    reserved {
        debug: { swdio: PA13, swclk: PA14 },
        // External loads on these held pins are unconfirmed.
        hold_high: [PC2, PC12],
    }
    execution {
        timebase: TIM5,
        software_vectors: { dispatch: SDIO, executor: SPI3 },
    }
}
