// Xiaomi Smart Air Purifier Elite · meb1 (provisional).

pinout! {
    motor {
        drive: PB5 on TIM3 channel 2 ActiveLow slew Low start_hz 225,
        feedback: PB4 Falling no_pull,
        rail: PD2 initial Low,
        release: PC0 initial High,
        cutoff: hardware_gate on TIM4,
    }
    spi {
        SPI2 (sck: PB13, mosi: PB15) pads processors::stm32f412::SPI_HIGH;
        display SSD1327 { cs: PB12 active_low, dc: PC6 command_low, reset: PB14 active_low, geometry: (128, 96), sequence: OffsetThenRemap, reset_ms: (10, 20) } pulls { cs: PULL_UP, sck: FLOATING }
        transfer DmaTx
    }
    serial {
        @reserved USART6 (tx: PA11, rx: PA12) diagnostic very_high_af8,
        USART1 (tx: PB6, rx: PB7) radio pads VeryHighBoth,
        USART2 (tx: PA2, rx: PA3) particle_sensor pads VeryHighBoth {
            control: PA0 initial Low BeforeI2c,
        },
    }
    i2c {
        I2C1 (scl: PB8, sda: PB9) fast slew Low internal_pullups true [
            EEPROM at 0x50,
            RFID at 0x28 { reset: PC12 initial Low probe AlternateThenClrc663 AfterDisplayPins },
        ],
        // The gas address is probed. A fitted sensor is optional.
        I2C3 (scl: PA8, sda: PC9) standard slew Low internal_pullups true [
            SHT4X at 0x44 { conversion: MilliUnits },
            CKS05T at 0x15 { interrupt: PA10 },
            GAS_PROBE at 0x58,
        ],
    }
    interlocks {
        door: PA5 open High pull Up,
    }
    buttons {
        primary: SharedFalling pull None,
    }
    indicators initial Off {
        TIM1 (carrier_hz: 100, resolution: Exact(1000), duty: Period) [
            air_light_1: PA9 => 2, lamp 0;
        ]
        TIM8 (carrier_hz: 100, resolution: Exact(1000), duty: Period) [
            air_light_2: PC7 => 2, lamp 1;
            air_light_3: PC8 => 3, lamp 2;
        ]
        TIM2 (carrier_hz: 200, resolution: Exact(1000), duty: Period) [
            key_light_1: PA15 => 1, lamp 3;
            key_light_2: PB10 => 3, lamp 4;
        ]
    }
    buzzer {
        output: PA7 on TIM14 channel 1 Chime initial Silent,
        strike: PA1 active_high initial Low,
    }
    treatment {
        plasma: PC11 active_high initial Low, uv: PB3 active_high initial Low,
    }
    reserved {
        debug: { swdio: PA13, swclk: PA14 },
        hold_high: [PB1, PC10, PC13],
        pull_and_hold_high: PC14,
    }
    execution {
        timebase: TIM5,
        software_vectors: { dispatch: SDIO, executor: SPI4 },
        radio_buffer_bytes: 512,
    }
}

board_catalogue! {
    use super::*;
    // See mcu/crates/bus-config/src/clock.rs for clock selection and spi.rs
    // for the display divider.
    use processors::stm32f412::STM32F412RE as CHIP;

    const SYSTEM_CLOCK_HZ: u32 = 72 * MEGAHERTZ;
    /// Xiaomi Smart Air Purifier Elite assembly and bus topology.
    pub const MEB1_BOARD: Board = Board {
        key: "meb1",
        id: "meb1 (provisional)",
        revision: Evidence::Unknown,
        marking: Evidence::Unknown,
        routing: Routing::Hal(crate::Hardware::Meb1Board, &routes::SCHEMATIC),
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
