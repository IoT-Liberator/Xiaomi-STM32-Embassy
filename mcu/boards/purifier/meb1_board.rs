// Xiaomi Smart Air Purifier Elite · meb1 (provisional).

pinout! {
    fan: TIM3, PB5, 2, ITR3,
    spi {
        SPI2 (sck: PB13, mosi: PB15) pads processors::stm32f412::SPI_HIGH;
        display SSD1327 { cs: PB12, dc: PC6, reset: PB14 }
        dma DMA1_CH4, irq DMA1_STREAM4
    }
    serial {
        USART1 (tx: PB6, rx: PB7) radio,
        USART2 (tx: PA2, rx: PA3) particle_sensor {
            control: PA0 initial Low,
        },
    }
    i2c {
        I2C1 (scl: PB8, sda: PB9) fast slew Low internal_pullups true [
            EEPROM at 0x50,
            RFID at 0x28 { reset: PC12 initial Low probe AlternateThenClrc663 },
        ],
        // The gas address is probed. A fitted sensor is optional.
        I2C3 (scl: PA8, sda: PC9) standard slew Low internal_pullups true [
            SHT4X at 0x44,
            CKS05T at 0x15 { interrupt: PA10 },
            GAS_PROBE at 0x58,
        ],
    }
    hal {
        buzzer: TIM14, PA7, 1,
        reserve(p, tone_pin) [
            af(p.PA11, 8),
            af(p.PA12, 8), // USART6
            af(tone_pin, 9),
            @air_light_1: PA9 => af(air_light_1, 1),
            @key_light_1: PA15 => af(key_light_1, 1),
            @key_light_2: PB10 => af(key_light_2, 1),
            @air_light_2: PC7 => af(air_light_2, 3),
            @air_light_3: PC8 => af(air_light_3, 3),
            @strike: PA1 => CHIME_STRIKE.claim(strike),
            latch(p.PB1, High),
            latch(p.PC10, High),
            latch(p.PC13, High),
            latch(p.PC14, High),
            @uv: PB3 => UV.claim(uv),
            @plasma: PC11 => PLASMA.claim(plasma),
        ],
        key_line: SharedInterrupt,
        edges { tach: EXTI4, contact: EXTI5, key: EXTI10 }
        deadline: TIM4, timebase: TIM5,
        motor_executor: SPI4, motor_tick: SDIO,
        pins {
            rail: PD2,
            release: PC0,
            tach: PB4,
            contact: PA5,
        }
    }
}

board_catalogue! {
    use super::*;
    // Device addresses and electrical limits live in mcu/crates/drivers/timing.rs.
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
        routing: Routing::Hal(crate::Hardware::Meb1Board),
        #[cfg(not(target_arch = "arm"))]
        host_routing: Some(routes::HOST),
        contacts: Contacts {
            door: OpenLevel::High,
            lid: None,
        },
        buzzer: Buzzer::Chime,
        stages: Stages::PlasmaAndUv,
        indicator_channels: (3, 2),
        motor_timer: routes::MOTOR_TIMER,
        processor: &CHIP,
        clocks: CHIP.clocks.resolve(Oscillator::Internal, SYSTEM_CLOCK_HZ),
        buses: routes::BUSES,
        reservations: Reservations::NONE.with_retention(crate::memory::Retention::BackupRegisters),
        reset: ResetCircuit::POWER_ON_BACKED,
        climate: Some(Climate::MilliUnits),
        gas: Some(GasPort::Optional),

        particle_control: ParticleControl::Scheduled {
            recovery_low_ms: None,
        },
    };
}
