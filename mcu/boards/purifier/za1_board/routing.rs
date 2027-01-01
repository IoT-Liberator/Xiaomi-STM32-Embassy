pinout! {
    fan: TIM2, PA1, 2, ITR3,
    miio: USART2, particles: UART4, gestures: USART1,
    display: SPI2, DMA1_CH5, DMA1_CHANNEL5,
    i2c { storage: I2C1, climate: I2C2 }
    hal {
        buzzer: TIM8, PC8, 3,
        reserve(p, tone_pin) [
            af(p.PA6),
            af(p.PA7),
            af(p.PB0),
            af(p.PB1),
            af(tone_pin),
            latch(p.PC2, High),
            latch(p.PC12, High),
        ],
        edges { tach: EXTI0, contact: EXTI4, key: EXTI7 }
        deadline: TIM4, timebase: TIM5,
        motor_executor: SPI3, motor_tick: SDIO,
        pins {
            sensor: PA15,
            tach: PA0,
            contact: PB4,
            key: PC7,
            key2: PC15,

            storage_scl: PB6,
            storage_sda: PB7,
            climate_scl: PB10,
            climate_sda: PB11,
            oled_cs: PB12,
            oled_sck: PB13,
            oled_mosi: PB15,
            oled_dc: PB14,
            oled_rst: PC6,
            rfid_rst: PB8,
            miio_rx: PA3,
            miio_tx: PA2,
            pm_rx: PC11,
            pm_tx: PC10,
            gestures_rx: PA10,
            gestures_tx: PA9,
        }
    }
}
