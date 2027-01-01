// Xiaomi Smart Air Purifier 4 Pro · AC-M15-SC_B01.
// Pulse length includes one extra millisecond for timestamp truncation.

pinout! {
    fan: TIM4, PB8, 3, ITR2,
    spi {
        SPI2 (sck: PB13, mosi: PB15) pads processors::gd32f30x::SPI_10MHZ;
        display SSD1327 { cs: PB12, dc: PC6, reset: PC7 }
        dma DMA1_CH5, irq DMA1_CHANNEL5
    }
    serial {
        UART4 (tx: PC10, rx: PC11) radio,
        USART2 (tx: PA2, rx: PA3) particle_sensor {
            control: PA1 initial Low,
        },
    }
    i2c {
        I2C2 (scl: PB10, sda: PB11) standard slew Low internal_pullups false [
            EEPROM at 0x50,
            SHT4X at 0x44,
            RFID at 0x28 { reset: PB2 initial Low probe Clrc663 },
        ],
    }
    hal {
        buzzer: TIM8, PC9, 4,
        reserve(p, tone_pin) [
            af(p.PC12),
            idle::rx(p.PD2), // UART5
            @air_light_1: PA9 => af(air_light_1),
            @air_light_2: PA10 => af(air_light_2),
            @air_light_3: PA11 => af(air_light_3),
            af(tone_pin),
            latch(p.PA15, High),
            latch(p.PC8, High),
            latch(p.PB4, High),
            @ionizer: PC13 => IONIZER.claim(ionizer),
        ],
        key_line: ActiveLow,
        edges { tach: EXTI9, contact: EXTI4, key: EXTI7, lid: EXTI5 }
        deadline: TIM3, timebase: TIM5,
        motor_executor: SPI3, motor_tick: SDIO,
        pins {
            rail: PB5,
            buzzer_enable: PB14, // Supply enable, independent of the tone.
            tach: PB9,
            contact: PC4,
            lid: PA5,
            key: PB7,
            key2: PB6,
            key3: PB0,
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
    /// Xiaomi Smart Air Purifier 4 Pro assembly and bus topology.
    pub const AC_M15_SC_B01: Board = Board {
        key: "ac-m15-sc-b01",
        id: "AC-M15-SC_B01",
        revision: Evidence::Confirmed("1.5"),
        marking: Evidence::Confirmed("GD32F303RCT6"),
        routing: Routing::Hal(crate::Hardware::AcM15ScB01),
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
        clocks: CHIP.clocks.resolve(Oscillator::Internal, SYSTEM_CLOCK_HZ),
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
