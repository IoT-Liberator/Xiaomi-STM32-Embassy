// The SSD1327 rate follows the pad and device limits.
// See cargo xtask inspect --product mb3 --explain and docs/architecture/clock-tree.md.
board! {
    /// Mi Air Purifier 3H assembly and bus topology.
    pub const AC_M6_B01;
    key: "ac-m6-b01", id: "AC-M6-B01", revision: Confirmed("REV 3-XR"),
    processor: stm32f412::STM32F412RE {
        marking: Confirmed("STM32F412RET6"),
        oscillator: InferredCrystal(16 MHz), frequency: 56 MHz,
        rtc: Enabled, reset: POWER_AND_BROWNOUT, retention: StartupSram,
    }
    motor {
        drive: PA1 on TIM5 channel 2 ActiveHigh slew VeryHigh,
        feedback: PA0 Rising no_pull,
        cutoff: hardware_gate on TIM4,
    }
    spi {
        SPI2 (sck: PB13, mosi: PB15) pads SPI_VERY_HIGH;
        display SSD1327 {
            cs: PB12 active_low initial High,
            dc: PB14 command_low initial Low,
            reset: PC6 active_low initial Low,
            geometry: (128, 96), sequence: Clear, reset_ms: (1, 10),
        }
        transfer DmaTx
    }
    serial 8N1 idle High {
        USART1 (tx: PA9, rx: PA10) radio pads TxMediumRxLowNoPull,
        USART6 (tx: PA11, rx: PA12) particle_sensor pads TxMediumRxLowNoPull {
            control: PA15 initial High AfterI2c recovery_only minimum_low_ms 1000,
            // Possible auxiliary connection. Keep the line high.
            auxiliary: PC10 hold High,
        },
    }
    i2c {
        // FT24C64A, an SHT3x-compatible sensor and a reader whose
        // version response matches the CLRC663 family.
        I2C1 (scl: PB6, sda: PB7) standard slew Medium internal_pullups true [
            FT24C64A at 0x50,
            SHT3X at 0x44,
            RFID at 0x28 { reset: PB8 initial High probe Clrc663ResetHigh BeforeDisplay },
        ],
        I2C3 (scl: PA8, sda: PC9) standard slew Medium internal_pullups true [
            TOUCH at 0x10 { interrupt: PC7 rising no_pull },
        ],
    }
    interlocks {
        door: PB4 open High pull None,
    }
    buttons {
        rear: PC12 ActiveLow pull None,
    }
    indicators ActiveHigh idle Low initial Off {
        (carrier_hz: 10_000, resolution: Prefer(700), duty: Reload) {
            TIM13 { green: PA6 channel 1, }
            TIM14 { orange: PA7 channel 1, }
            TIM3 { red: PB0 channel 3, }
        }
    }
    buzzer {
        output: PC8 on TIM8 channel 3 Gate ActiveHigh idle Low initial Silent,
    }
    reserved {
        debug: { swdio: PA13, swclk: PA14, swo: PB3 },
        // Hold the pad without assigning an unconfirmed external load.
        hold_high_after_inputs: PB9,
        // Electrical role and polarity unconfirmed.
        leave_unconfigured: [PC2],
    }
    execution {
        timebase: TIM2,
        software_vectors: { dispatch: SDIO, executor: SPI4 },
    }
}
