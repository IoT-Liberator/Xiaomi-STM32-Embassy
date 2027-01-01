// Xiaomi Smart Air Purifier 4 Pro · AC-M15-SC_B01.
// Pulse length includes one extra millisecond for timestamp truncation.

pinout! {
    motor {
        drive: PB8 on TIM4 channel 3 ActiveHigh slew Low start_hz 225,
        feedback: PB9 Falling no_pull,
        rail: PB5 initial High,
        cutoff: hardware_gate on TIM3,
    }
    spi {
        SPI2 (sck: PB13, mosi: PB15) pads processors::gd32f30x::SPI_10MHZ;
        display SSD1327 { cs: PB12 active_low, dc: PC6 command_low, reset: PC7 active_low, geometry: (128, 96), sequence: RemapThenOffset, reset_ms: (10, 20) }
        transfer DmaTx
    }
    serial {
        @reserved UART5 (tx: PC12, rx: PD2) diagnostic low_tx_floating_rx,
        UART4 (tx: PC10, rx: PC11) radio pads Tx2MHz,
        USART2 (tx: PA2, rx: PA3) particle_sensor pads Tx2MHz {
            control: PA1 initial Low BeforeI2c,
        },
    }
    i2c {
        I2C2 (scl: PB10, sda: PB11) standard slew Low internal_pullups false [
            EEPROM at 0x50,
            SHT4X at 0x44 { conversion: WholePercent },
            RFID at 0x28 { reset: PB2 initial Low probe Clrc663 AfterDisplayPins },
        ],
    }
    interlocks {
        door: PC4 open High pull Up,
        lid: PA5 open High pull Up,
    }
    buttons {
        primary: ActiveLow pull Up,
        keys: [PB7, PB6 active_low, PB0 active_low],
    }
    indicators initial Off {
        TIM1 (carrier_hz: 1000, resolution: Exact(1000), duty: Period) [
            air_light_1: PA9 => 2, inactive;
            air_light_2: PA10 => 3, lamp 0;
            air_light_3: PA11 => 4, lamp 1;
        ]
    }
    buzzer {
        output: PC9 on TIM8 channel 4 Sequenced initial Silent,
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
        hold_high: [PA15, PB4],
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
    /// Xiaomi Smart Air Purifier 4 Pro assembly and bus topology.
    pub const AC_M15_SC_B01: Board = Board {
        key: "ac-m15-sc-b01",
        id: "AC-M15-SC_B01",
        revision: Evidence::Confirmed("1.5"),
        marking: Evidence::Confirmed("GD32F303RCT6"),
        routing: Routing::Hal(crate::Hardware::AcM15ScB01, &routes::SCHEMATIC),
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
            recovery_low_ms: Some(1101),
        },
    };
}
