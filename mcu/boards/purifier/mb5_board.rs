// Xiaomi Smart Air Purifier 4 · mb5 (provisional).
// The 16 MHz crystal is inferred from the original clock setup.
// Pulse length includes one extra millisecond for timestamp truncation.

pinout! {
    motor {
        drive: PA1 on TIM2 channel 2 ActiveHigh slew Low start_hz 225,
        feedback: PA0 Falling no_pull,
        rail: PC3 initial High,
        cutoff: hardware_gate on TIM4,
    }
    spi {
        SPI2 (sck: PB13, mosi: PB15) pads processors::gd32f30x::SPI_10MHZ;
        display SSD1327 { cs: PB12 active_low, dc: PB14 command_low, reset: PC6 active_low, geometry: (128, 96), sequence: RemapThenOffset, reset_ms: (10, 20) }
        transfer DmaTx
    }
    serial {
        @reserved USART2 (tx: PA2, rx: PA3) diagnostic low_tx_floating_rx,
        USART1 (tx: PA9, rx: PA10) radio pads Tx2MHz,
        UART4 (tx: PC10, rx: PC11) particle_sensor pads Tx2MHz {
            control: PA15 initial Low BeforeI2c,
        },
    }
    i2c {
        I2C1 (scl: PB6, sda: PB7) standard slew Low internal_pullups false [
            EEPROM at 0x50,
            SHT4X at 0x44 { conversion: WholePercent },
            RFID at 0x28 { reset: PB8 initial Low probe Clrc663 AfterDisplayPins },
        ],
    }
    interlocks {
        door: PB4 open High pull Up,
        lid: PD2 open High pull Up,
    }
    buttons {
        primary: ActiveLow pull Up,
        keys: [PB10, PB11 active_low, PC12 active_low],
    }
    indicators initial Off {
        TIM3 (carrier_hz: 1000, resolution: Exact(1000), duty: Period) [
            air_light_1: PA6 => 1, lamp 0;
            air_light_2: PA7 => 2, inactive;
            air_light_3: PB0 => 3, lamp 1;
        ]
    }
    buzzer {
        output: PC8 on TIM8 channel 3 Sequenced initial Silent,
    }
    treatment {
        ionizer: PC13 active_high initial Low,
    }
    reserved {
        debug: { swdio: PA13, swclk: PA14 },
        hold_high: [PA5, PA11, PC7],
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
    use processors::gd32f30x::GD32F30X_RC as CHIP;

    const SYSTEM_CLOCK_HZ: u32 = 72 * MEGAHERTZ;
    /// Xiaomi Smart Air Purifier 4 assembly and bus topology.
    pub const MB5_BOARD: Board = Board {
        key: "mb5",
        id: "mb5 (provisional)",
        revision: Evidence::Unknown,
        marking: Evidence::Unknown,
        routing: Routing::Hal(crate::Hardware::Mb5Board, &routes::SCHEMATIC),
        contacts: routes::CONTACTS,
        buzzer: routes::BUZZER,
        stages: routes::STAGES,
        indicators: routes::INDICATORS,
        motor_timer: routes::MOTOR_TIMER,
        processor: &CHIP,
        clocks: CHIP
            .clocks
            .resolve(Oscillator::Crystal(16 * MEGAHERTZ), SYSTEM_CLOCK_HZ),
        buses: routes::BUSES,
        reservations: Reservations::NONE.with_retention(crate::memory::Retention::BackupRegisters),
        reset: ResetCircuit::POWER_ON_BACKED,

        particle_control: ParticleControl::Scheduled {
            recovery_low_ms: Some(1101),
        },
    };
}
