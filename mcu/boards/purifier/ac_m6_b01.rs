// Mi Air Purifier 3H · AC-M6-B01.
// The 16 MHz crystal is inferred from the original clock setup.
// `cargo xtask inspect --product mb3` reports the resolved SPI2 rate,
// divider and limiting constraint for this SSD1327. See the worked example
// in docs/architecture/clock-tree.md for the panel voltage assumption.
// Pulse length includes one extra millisecond for timestamp truncation.

pinout! {
    motor {
        drive: PA1 on TIM5 channel 2 ActiveHigh slew VeryHigh start_hz 1000,
        feedback: PA0 Rising no_pull,
        cutoff: hardware_gate on TIM4,
    }
    spi {
        SPI2 (sck: PB13, mosi: PB15) pads processors::stm32f412::SPI_VERY_HIGH;
        display SSD1327 { cs: PB12 active_low, dc: PB14 command_low, reset: PC6 active_low, geometry: (128, 96), sequence: Clear, reset_ms: (1, 10) }
        transfer DmaTx
    }
    serial {
        USART1 (tx: PA9, rx: PA10) radio pads Hal,
        USART6 (tx: PA11, rx: PA12) particle_sensor pads Hal {
            control: PA15 initial High AfterI2c,
            // Possible auxiliary connection. Keep the line high.
            auxiliary: PC10 initial High,
        },
    }
    i2c {
        // FT24C64A, an SHT3x-compatible sensor and a reader whose
        // version response matches the CLRC663 family.
        I2C1 (scl: PB6, sda: PB7) standard slew Medium internal_pullups true [
            EEPROM at 0x50,
            SHT3X at 0x44,
            RFID at 0x28 { reset: PB8 initial High probe Clrc663 BeforeDisplay },
        ],
        I2C3 (scl: PA8, sda: PC9) standard slew Medium internal_pullups true [
            TOUCH at 0x10 { interrupt: PC7 },
        ],
    }
    interlocks {
        door: PB4 open High pull None,
    }
    buttons {
        primary: DedicatedRising pull None,
        rear: PC12 active_low no_pull,
    }
    indicators initial Off {
        TIM13 (carrier_hz: 10_000, resolution: Prefer(700), duty: Reload) [
            green: PA6 => 1, lamp 0;
        ]
        TIM14 (carrier_hz: 10_000, resolution: Prefer(700), duty: Reload) [
            orange: PA7 => 1, lamp 1;
        ]
        TIM3 (carrier_hz: 10_000, resolution: Prefer(700), duty: Reload) [
            red: PB0 => 3, lamp 2;
        ]
    }
    buzzer {
        output: PC8 on TIM8 channel 3 Gate initial Silent,
    }
    reserved {
        debug: { swdio: PA13, swclk: PA14, swo: PB3 },
        hold_high_after_inputs: PB9,
        // Electrical role and polarity unconfirmed.
        leave_unconfigured: [PC2],
    }
    execution {
        timebase: TIM2,
        software_vectors: { dispatch: SDIO, executor: SPI4 },
        radio_buffer_bytes: 1024,
    }
}

board_catalogue! {
    use super::*;
    // SPI2 takes APB1 from mcu/crates/bus-config/src/clock.rs. SpiPort::resolve
    // in spi.rs divides it to satisfy both the SSD1327 limits in crates/drivers/timing.rs
    // and the pad limit in processors/stm32f412/mod.rs. The HAL applies the result
    // in purifier-boards/src/board/pinout.rs (display_config).
    use processors::stm32f412::STM32F412RE as CHIP;

    const SYSTEM_CLOCK_HZ: u32 = 56 * MEGAHERTZ;
    /// Mi Air Purifier 3H assembly and bus topology.
    pub const AC_M6_B01: Board = Board {
        key: "ac-m6-b01",
        id: "AC-M6-B01",
        revision: Evidence::Confirmed("REV 3-XR"),
        marking: Evidence::Confirmed("STM32F412RET6"),
        routing: Routing::Hal(crate::Hardware::AcM6B01, &routes::SCHEMATIC),
        contacts: routes::CONTACTS,
        buzzer: routes::BUZZER,
        stages: routes::STAGES,
        indicators: routes::INDICATORS,
        motor_timer: routes::MOTOR_TIMER,
        processor: &CHIP,
        clocks: CHIP
            .clocks
            .resolve(Oscillator::Crystal(16 * MEGAHERTZ), SYSTEM_CLOCK_HZ)
            .with_rtc(),
        buses: routes::BUSES,
        reservations: Reservations::NONE.with_retention(crate::memory::Retention::StartupSram),
        reset: ResetCircuit::POWER_AND_BROWNOUT,

        particle_control: ParticleControl::RecoveryOnly { low_ms: 1001 },
    };
}
