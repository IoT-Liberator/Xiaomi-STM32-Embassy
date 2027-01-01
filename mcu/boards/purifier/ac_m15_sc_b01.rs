board! {
    /// Xiaomi Smart Air Purifier 4 Pro assembly and bus topology.
    pub const AC_M15_SC_B01;
    key: "ac-m15-sc-b01", id: "AC-M15-SC_B01", revision: Confirmed("1.5"),
    processor: gd32f30x::GD32F30X_RC {
        marking: Confirmed("GD32F303RCT6"),
        oscillator: Internal, frequency: 72 MHz,
        rtc: Disabled, reset: POWER_ON_BACKED, retention: BackupRegisters,
    }
    motor {
        drive: PB8 on TIM4 channel 3 ActiveHigh slew Low,
        feedback: PB9 Falling no_pull,
        // Observed motor control levels. External circuit unconfirmed.
        rail: PB5 initial High run High latched,
        cutoff: hardware_gate on TIM3,
    }
    spi {
        SPI2 (sck: PB13, mosi: PB15) pads SPI_10MHZ;
        display SSD1327 {
            cs: PB12 active_low initial High,
            dc: PC6 command_low initial Low,
            reset: PC7 active_low initial Low,
            geometry: (128, 96), sequence: RemapThenOffset, reset_ms: (10, 20),
        }
        transfer DmaTx
    }
    serial 8N1 idle High {
        @reserved UART5 (tx: PC12, rx: PD2) diagnostic low_tx_floating_rx,
        UART4 (tx: PC10, rx: PC11) radio pads Tx2MHzRxFloating,
        USART2 (tx: PA2, rx: PA3) particle_sensor pads Tx2MHzRxFloating {
            control: PA1 initial Low BeforeI2c scheduled_high minimum_low_ms 1100,
        },
    }
    i2c {
        I2C2 (scl: PB10, sda: PB11) standard slew Low internal_pullups false [
            EEPROM at 0x50,
            SHT4X at 0x44 { wait: Ms10, all_ones: Reject },
            RFID at 0x28 { reset: PB2 initial Low probe Clrc663ResetHigh AfterDisplayPins },
        ],
    }
    interlocks {
        door: PC4 open High pull Up,
        lid: PA5 open High pull Up,
    }
    buttons {
        primary: PB7 ActiveLow pull Up,
        secondary: PB6 ActiveLow pull Up,
        tertiary: PB0 ActiveLow pull Up,
    }
    indicators ActiveHigh idle Low initial Off {
        (carrier_hz: 1000, resolution: Exact(1000), duty: Period) {
            TIM1 {
                inactive: PA9 channel 2,
                air_primary: PA10 channel 3,
                air_secondary: PA11 channel 4,
            }
        }
    }
    buzzer {
        output: PC9 on TIM8 channel 4 Sequenced ActiveHigh idle Low initial Silent,
        enable: PB14 initial Low,
    }
    treatment {
        ionizer: PC13 active_high initial Low,
    }
    reserved {
        debug: { swdio: PA13, swclk: PA14 },
        // Dropping PC8 across loader handoff restarts the radio. Its exact
        // supply function is inferred. Reset the peripheral blocks around it.
        handoff: reset_peripherals_holding_high PC8,
        // External loads on these held pins are unconfirmed.
        hold_high: [PA15, PB4],
    }
    execution {
        timebase: TIM5,
        software_vectors: { dispatch: SDIO, executor: SPI3 },
    }
}
