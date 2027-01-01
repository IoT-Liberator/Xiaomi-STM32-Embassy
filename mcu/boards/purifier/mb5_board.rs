// The provisional wiring ID is the product suffix. The PCB marking is unknown.
board! {
    /// Xiaomi Smart Air Purifier 4 assembly and bus topology.
    pub const MB5_BOARD;
    key: "mb5", id: "mb5 (provisional)", revision: Unknown,
    processor: gd32f30x::GD32F30X_RC {
        marking: Unknown,
        oscillator: InferredCrystal(16 MHz), frequency: 72 MHz,
        rtc: Disabled, reset: POWER_ON_BACKED, retention: BackupRegisters,
    }
    motor {
        drive: PA1 on TIM2 channel 2 ActiveHigh slew Low,
        feedback: PA0 Falling no_pull,
        // Observed motor control levels. External circuit unconfirmed.
        rail: PC3 initial High run High latched,
        cutoff: hardware_gate on TIM4,
    }
    spi {
        SPI2 (sck: PB13, mosi: PB15) pads SPI_10MHZ;
        display SSD1327 {
            cs: PB12 active_low initial High,
            dc: PB14 command_low initial Low,
            reset: PC6 active_low initial Low,
            geometry: (128, 96), sequence: RemapThenOffset, reset_ms: (10, 20),
        }
        transfer DmaTx
    }
    serial 8N1 idle High {
        @reserved USART2 (tx: PA2, rx: PA3) diagnostic low_tx_floating_rx,
        USART1 (tx: PA9, rx: PA10) radio pads Tx2MHzRxFloating,
        UART4 (tx: PC10, rx: PC11) particle_sensor pads Tx2MHzRxFloating {
            control: PA15 initial Low BeforeI2c scheduled_high minimum_low_ms 1100,
        },
    }
    i2c {
        I2C1 (scl: PB6, sda: PB7) standard slew Low internal_pullups false [
            EEPROM at 0x50,
            SHT4X at 0x44 { wait: Ms10, all_ones: Reject },
            RFID at 0x28 { reset: PB8 initial Low probe Clrc663ResetHigh AfterDisplayPins },
        ],
    }
    interlocks {
        door: PB4 open High pull Up,
        lid: PD2 open High pull Up,
    }
    buttons {
        primary: PB10 ActiveLow pull Up,
        secondary: PB11 ActiveLow pull Up,
        tertiary: PC12 ActiveLow pull Up,
    }
    indicators ActiveHigh idle Low initial Off {
        (carrier_hz: 1000, resolution: Exact(1000), duty: Period) {
            TIM3 {
                air_primary: PA6 channel 1,
                inactive: PA7 channel 2,
                air_secondary: PB0 channel 3,
            }
        }
    }
    buzzer {
        output: PC8 on TIM8 channel 3 Sequenced ActiveHigh idle Low initial Silent,
    }
    treatment {
        ionizer: PC13 active_high initial Low,
    }
    reserved {
        debug: { swdio: PA13, swclk: PA14 },
        // External loads on these held pins are unconfirmed.
        hold_high: [PA5, PA11, PC7],
    }
    execution {
        timebase: TIM5,
        software_vectors: { dispatch: SDIO, executor: SPI3 },
    }
}
