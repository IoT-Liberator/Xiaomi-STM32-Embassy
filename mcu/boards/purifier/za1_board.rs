// Smartmi Air Purifier · za1 (provisional).

pinout! {
    motor {
        drive: PA1 on TIM2 channel 2 ActiveHigh slew Low start_hz 225,
        feedback: PA0 Falling no_pull,
        cutoff: hardware_gate on TIM4,
    }
    spi {
        SPI2 (sck: PB13, mosi: PB15) pads processors::gd32f30x::SPI_10MHZ;
        display SSD1320 { cs: PB12 active_low, dc: PB14 command_low, reset: PC6 active_low, geometry: (128, 96), sequence: Clear, reset_ms: (10, 20) }
        transfer DmaTx
    }
    serial {
        USART2 (tx: PA2, rx: PA3) radio pads Tx2MHz,
        UART4 (tx: PC10, rx: PC11) particle_sensor pads Tx50MHz {
            control: PA15 initial Low BeforeI2c,
        },
        USART1 (tx: PA9, rx: PA10) GESTURES pads Tx50MHz,
    }
    i2c {
        I2C1 (scl: PB6, sda: PB7) standard slew Low internal_pullups false [
            EEPROM at 0x50,
            RFID at 0x28 { reset: PB8 initial Low probe Clrc663 AfterDisplayPins },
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
        primary: ActiveHigh pull None,
        keys: [PC7, PC15 active_low],
    }
    indicators initial Off {
        TIM3 (carrier_hz: 1000, resolution: Exact(1000), duty: Period) [
            air_light_1: PA6 => 1, lamp 0;
            air_light_2: PA7 => 2, lamp 1;
            air_light_3: PB0 => 3, lamp 2;
            key_light_1: PB1 => 4, lamp 3;
        ]
    }
    buzzer {
        output: PC8 on TIM8 channel 3 Sequenced initial Silent,
    }
    reserved {
        debug: { swdio: PA13, swclk: PA14 },
        hold_high: [PC2, PC12],
    }
    execution {
        timebase: TIM5,
        software_vectors: { dispatch: SDIO, executor: SPI3 },
        radio_buffer_bytes: 512,
    }
}

board_catalogue! {
    use super::*;
    // See mcu/crates/bus-config/src/clock.rs for clock selection and spi.rs
    // for the display divider.
    use processors::gd32f30x::GD32F30X_RE as CHIP;

    const SYSTEM_CLOCK_HZ: u32 = 120 * MEGAHERTZ;
    /// Smartmi Air Purifier assembly and bus topology.
    pub const ZA1_BOARD: Board = Board {
        key: "za1",
        id: "za1 (provisional)",
        revision: Evidence::Unknown,
        marking: Evidence::Unknown,
        routing: Routing::Hal(crate::Hardware::Za1Board, &routes::SCHEMATIC),
        contacts: routes::CONTACTS,
        buzzer: routes::BUZZER,
        stages: routes::STAGES,
        indicators: routes::INDICATORS,
        motor_timer: routes::MOTOR_TIMER,
        processor: &CHIP,
        clocks: CHIP.clocks.resolve(Oscillator::Internal, SYSTEM_CLOCK_HZ),
        buses: routes::BUSES,
        reservations: Reservations::NONE.with_retention(crate::memory::Retention::BackupRegisters),
        reset: ResetCircuit::POWER_ON_BACKED,

        particle_control: ParticleControl::Scheduled {
            recovery_low_ms: None,
        },
    };
}
