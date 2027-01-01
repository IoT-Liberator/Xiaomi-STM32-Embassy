// Mi Air Purifier 3H · AC-M6-B01.
// The 16 MHz crystal is inferred from the original clock setup.
// `cargo xtask inspect --product mb3` reports the resolved SPI2 rate,
// divider and limiting constraint for this SSD1327. See the worked example
// in docs/architecture/clock-tree.md for the panel voltage assumption.
// Pulse length includes one extra millisecond for timestamp truncation.

pinout! {
    fan: TIM5, PA1, 2, ITR2,
    spi {
        SPI2 (sck: PB13, mosi: PB15) pads processors::stm32f412::SPI_VERY_HIGH;
        display SSD1327 { cs: PB12, dc: PB14, reset: PC6 }
        dma DMA1_CH4, irq DMA1_STREAM4
    }
    serial {
        USART1 (tx: PA9, rx: PA10) radio,
        USART6 (tx: PA11, rx: PA12) particle_sensor {
            control: PA15 initial High,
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
            RFID at 0x28 { reset: PB8 initial High probe Clrc663 },
        ],
        I2C3 (scl: PA8, sda: PC9) standard slew Medium internal_pullups true [
            TOUCH at 0x10 { interrupt: PC7 },
        ],
    }
    hal {
        buzzer: TIM8, PC8, 3,
        reserve(p, tone_pin) (),
        key_line: DedicatedInterrupt,
        edges { tach: EXTI0, contact: EXTI4, key: EXTI7 }
        deadline: TIM4, timebase: TIM2,
        motor_executor: SPI4, motor_tick: SDIO, touch_irq: EXTI9_5,
        pins {
            idle_high: PB9,
            tach: PA0,
            contact: PB4,
            rear_button: PC12,
            red_timer: TIM3,
            green_timer: TIM13,
            orange_timer: TIM14,
            green: PA6,
            orange: PA7,
            red: PB0,
        }
    }
}

board_catalogue! {
    use super::*;
    // SPI2 takes APB1 from mcu/crates/bus-config/src/clock.rs. SpiPort::resolve
    // in spi.rs divides it to satisfy both the SSD1327 limits in crates/drivers/timing.rs
    // and the pad limit in processors/stm32f412/mod.rs. The HAL applies the result
    // in purifier-boards/src/drivers/io.rs (spi_config).
    use processors::stm32f412::STM32F412RE as CHIP;

    const SYSTEM_CLOCK_HZ: u32 = 56 * MEGAHERTZ;
    /// Mi Air Purifier 3H assembly and bus topology.
    pub const AC_M6_B01: Board = Board {
        key: "ac-m6-b01",
        id: "AC-M6-B01",
        revision: Evidence::Confirmed("REV 3-XR"),
        marking: Evidence::Confirmed("STM32F412RET6"),
        routing: Routing::Hal(crate::Hardware::AcM6B01),
        #[cfg(not(target_arch = "arm"))]
        host_routing: Some(routes::HOST),
        contacts: Contacts {
            door: OpenLevel::High,
            lid: None,
        },
        buzzer: Buzzer::Gate,
        stages: Stages::None,
        indicator_channels: (3, 0),
        motor_timer: routes::MOTOR_TIMER,
        processor: &CHIP,
        clocks: CHIP
            .clocks
            .resolve(Oscillator::Crystal(16 * MEGAHERTZ), SYSTEM_CLOCK_HZ)
            .with_rtc(),
        buses: routes::BUSES,
        reservations: Reservations::NONE.with_retention(crate::memory::Retention::StartupSram),
        reset: ResetCircuit::POWER_AND_BROWNOUT,
        climate: Some(Climate::Periodic),
        gas: None,

        particle_control: ParticleControl::RecoveryOnly { low_ms: 1001 },
    };
}
