// The provisional wiring ID is the product suffix. The PCB marking is unknown.
board! {
    /// Xiaomi Smart Air Purifier Elite assembly and bus topology.
    pub const MEB1_BOARD;
    key: "meb1", id: "meb1 (provisional)", revision: Unknown,
    processor: stm32f412::STM32F412RE {
        marking: Unknown,
        oscillator: Internal, frequency: 72 MHz,
        rtc: Disabled, reset: POWER_ON_BACKED, retention: BackupRegisters,
    }
    motor {
        drive: PB5 on TIM3 channel 2 ActiveLow slew Low,
        feedback: PB4 Falling no_pull,
        // Observed motor control levels. External circuit unconfirmed.
        rail: PD2 initial Low run High sequenced,
        release: PC0 initial High run High interlock Low,
        cutoff: hardware_gate on TIM4,
    }
    spi {
        SPI2 (sck: PB13, mosi: PB15) pads SPI_HIGH;
        display SSD1327 {
            cs: PB12 active_low initial High,
            dc: PC6 command_low initial Low,
            reset: PB14 active_low initial Low,
            geometry: (128, 96), sequence: OffsetThenRemap, reset_ms: (10, 20),
        } pulls { cs: PULL_UP, sck: FLOATING }
        transfer DmaTx
    }
    serial 8N1 idle High {
        @reserved USART6 (tx: PA11, rx: PA12) diagnostic very_high_af8,
        USART1 (tx: PB6, rx: PB7) radio pads VeryHighBothNoPull,
        USART2 (tx: PA2, rx: PA3) particle_sensor pads VeryHighBothNoPull {
            control: PA0 initial Low BeforeI2c scheduled_high,
        },
    }
    i2c {
        I2C1 (scl: PB8, sda: PB9) fast slew Low internal_pullups true [
            EEPROM at 0x50,
            RFID at 0x28 { reset: PC12 initial Low probe AlternateResetLowThenClrc663ResetHigh AfterDisplayPins },
        ],
        // The gas address is probed. A fitted sensor is optional.
        I2C3 (scl: PA8, sda: PC9) standard slew Low internal_pullups true [
            SHT4X at 0x44 { wait: Ms20, all_ones: Accept },
            CKS05T at 0x15 { interrupt: PA10 falling no_pull },
            GAS_PROBE at 0x58,
        ],
    }
    interlocks {
        door: PA5 open High pull Up,
    }
    buttons {}
    indicators ActiveHigh idle Low initial Off {
        (carrier_hz: 100, resolution: Exact(1000), duty: Period) {
            TIM1 { air_primary: PA9 channel 2, }
            TIM8 {
                air_secondary: PC7 channel 2,
                air_tertiary: PC8 channel 3,
            }
        }
        (carrier_hz: 200, resolution: Exact(1000), duty: Period) {
            TIM2 {
                key_primary: PA15 channel 1,
                key_secondary: PB10 channel 3,
            }
        }
    }
    buzzer {
        output: PA7 on TIM14 channel 1 Chime ActiveHigh idle Low initial Silent,
        strike: PA1 active_high initial Low,
    }
    treatment {
        plasma: PC11 active_high initial Low, uv: PB3 active_high initial Low,
    }
    reserved {
        debug: { swdio: PA13, swclk: PA14 },
        // External loads on these held pins are unconfirmed.
        hold_high: [PB1, PC10, PC13],
        pull_and_hold_high: PC14,
    }
    execution {
        timebase: TIM5,
        software_vectors: { dispatch: SDIO, executor: SPI4 },
    }
}
