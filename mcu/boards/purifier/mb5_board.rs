// Xiaomi Smart Air Purifier 4 · mb5 (provisional).
// The 16 MHz crystal is inferred from the original clock setup.
// Pulse length includes one extra millisecond for timestamp truncation.

pinout! {
    fan: TIM2, PA1, 2, ITR3,
    spi {
        SPI2 (sck: PB13, mosi: PB15) pads processors::gd32f30x::SPI_10MHZ;
        display SSD1327 { cs: PB12, dc: PB14, reset: PC6 }
        dma DMA1_CH5, irq DMA1_CHANNEL5
    }
    serial {
        USART1 (tx: PA9, rx: PA10) radio,
        UART4 (tx: PC10, rx: PC11) particle_sensor {
            control: PA15 initial Low,
        },
    }
    i2c {
        I2C1 (scl: PB6, sda: PB7) standard slew Low internal_pullups false [
            EEPROM at 0x50,
            SHT4X at 0x44,
            RFID at 0x28 { reset: PB8 initial Low probe Clrc663 },
        ],
    }
    hal {
        buzzer: TIM8, PC8, 3,
        reserve(p, tone_pin) [
            af(p.PA2),
            idle::rx(p.PA3), // USART2
            @air_light_1: PA6 => af(air_light_1),
            @air_light_2: PA7 => af(air_light_2),
            @air_light_3: PB0 => af(air_light_3),
            af(tone_pin),
            latch(p.PA5, High),
            latch(p.PA11, High),
            latch(p.PC7, High),
            @ionizer: PC13 => IONIZER.claim(ionizer),
        ],
        key_line: ActiveLow,
        edges { tach: EXTI0, contact: EXTI4, key: EXTI10, lid: EXTI2 }
        deadline: TIM4, timebase: TIM5,
        motor_executor: SPI3, motor_tick: SDIO,
        pins {
            rail: PC3,
            tach: PA0,
            contact: PB4,
            lid: PD2,
            key: PB10,
            key2: PB11,
            key3: PC12,
        }
    }
}

board_catalogue! {
    use super::*;
    // Device addresses and electrical limits live in mcu/crates/drivers/timing.rs.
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
        routing: Routing::Hal(crate::Hardware::Mb5Board),
        #[cfg(not(target_arch = "arm"))]
        host_routing: Some(routes::HOST),
        contacts: Contacts {
            door: OpenLevel::High,
            lid: Some(OpenLevel::High),
        },
        buzzer: Buzzer::Sequenced,
        stages: Stages::Ionizer,
        indicator_channels: (2, 0),
        motor_timer: routes::MOTOR_TIMER,
        processor: &CHIP,
        clocks: CHIP
            .clocks
            .resolve(Oscillator::Crystal(16 * MEGAHERTZ), SYSTEM_CLOCK_HZ),
        buses: routes::BUSES,
        reservations: Reservations::NONE.with_retention(crate::memory::Retention::BackupRegisters),
        reset: ResetCircuit::POWER_ON_BACKED,
        climate: Some(Climate::WholePercent),
        gas: None,

        particle_control: ParticleControl::Scheduled {
            recovery_low_ms: Some(1101),
        },
    };
}
