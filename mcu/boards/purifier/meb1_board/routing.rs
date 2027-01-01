pinout! {
    fan: TIM3, PB5, 2, ITR3,
    miio: USART1, particles: USART2,
    display: SPI2, DMA1_CH4, DMA1_STREAM4,
    i2c { storage: I2C1, climate: I2C3 }
    hal {
        buzzer: TIM14, PA7, 1,
        reserve(p, tone_pin) [
            af(p.PA11, 8),
            af(p.PA12, 8), // USART6
            af(tone_pin, 9),
            af(p.PA9, 1),
            af(p.PA15, 1),
            af(p.PB10, 1),
            af(p.PC7, 3),
            af(p.PC8, 3),
            CHIME_STRIKE.claim(p.PA1),
            latch(p.PB1, High),
            latch(p.PC10, High),
            latch(p.PC13, High),
            latch(p.PC14, High),
            UV.claim(p.PB3),
            PLASMA.claim(p.PC11),
        ],
        edges { tach: EXTI4, contact: EXTI5, key: EXTI10 }
        deadline: TIM4, timebase: TIM5,
        motor_executor: SPI4, motor_tick: SDIO,
        pins {
            sensor: PA0,
            rail: PD2,
            release: PC0,
            tach: PB4,
            contact: PA5,
            key: PA10,

            storage_scl: PB8,
            storage_sda: PB9,
            climate_scl: PA8,
            climate_sda: PC9,
            oled_cs: PB12,
            oled_sck: PB13,
            oled_mosi: PB15,
            oled_dc: PC6,
            oled_rst: PB14,
            rfid_rst: PC12,
            miio_rx: PB7,
            miio_tx: PB6,
            pm_rx: PA3,
            pm_tx: PA2,
        }
    }
}
