// Smartmi Air Purifier · za1 (provisional).

pinout! {
    fan: TIM2, PA1, 2, ITR3,
    spi {
        SPI2 (sck: PB13, mosi: PB15) pads processors::gd32f30x::SPI_10MHZ;
        display SSD1320 { cs: PB12, dc: PB14, reset: PC6 }
        dma DMA1_CH5, irq DMA1_CHANNEL5
    }
    serial {
        USART2 (tx: PA2, rx: PA3) radio,
        UART4 (tx: PC10, rx: PC11) particle_sensor {
            control: PA15 initial Low,
        },
        USART1 (tx: PA9, rx: PA10) GESTURES,
    }
    i2c {
        I2C1 (scl: PB6, sda: PB7) standard slew Low internal_pullups false [
            EEPROM at 0x50,
            RFID at 0x28 { reset: PB8 initial Low probe Clrc663 },
        ],
        I2C2 (scl: PB10, sda: PB11) standard slew Low internal_pullups false [
            SHT3X at 0x44,
            SGP30 at 0x58,
        ],
    }
    hal {
        buzzer: TIM8, PC8, 3,
        reserve(p, tone_pin) [
            @air_light_1: PA6 => af(air_light_1),
            @air_light_2: PA7 => af(air_light_2),
            @air_light_3: PB0 => af(air_light_3),
            @key_light_1: PB1 => af(key_light_1),
            af(tone_pin),
            latch(p.PC2, High),
            latch(p.PC12, High),
        ],
        key_line: ActiveHigh,
        edges { tach: EXTI0, contact: EXTI4, key: EXTI7 }
        deadline: TIM4, timebase: TIM5,
        motor_executor: SPI3, motor_tick: SDIO,
        pins {
            tach: PA0,
            contact: PB4,
            key: PC7,
            key2: PC15,
        }
    }
}

board_catalogue! {
    use super::*;
    // Device addresses and electrical limits live in mcu/crates/drivers/timing.rs.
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
        routing: Routing::Hal(crate::Hardware::Za1Board),
        #[cfg(not(target_arch = "arm"))]
        host_routing: Some(routes::HOST),
        contacts: Contacts {
            door: OpenLevel::High,
            lid: None,
        },
        buzzer: Buzzer::Sequenced,
        stages: Stages::None,
        indicator_channels: (3, 2),
        motor_timer: routes::MOTOR_TIMER,
        processor: &CHIP,
        clocks: CHIP.clocks.resolve(Oscillator::Internal, SYSTEM_CLOCK_HZ),
        buses: routes::BUSES,
        reservations: Reservations::NONE.with_retention(crate::memory::Retention::BackupRegisters),
        reset: ResetCircuit::POWER_ON_BACKED,
        climate: Some(Climate::Periodic),
        gas: Some(GasPort::Fitted),

        particle_control: ParticleControl::Scheduled {
            recovery_low_ms: None,
        },
    };
}
