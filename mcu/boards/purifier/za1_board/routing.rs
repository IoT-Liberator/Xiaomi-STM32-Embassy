pinout! {
    fan: TIM2, PA1, 2, ITR3,
    miio: USART2, particles: UART4, gestures: USART1,
    display: SPI2, DMA1_CH5, DMA1_CHANNEL5,
    i2c {
        storage: I2C1 (storage_scl: PB6, storage_sda: PB7) standard [
            EEPROM at 0x50, RFID at 0x28,
        ],
        climate: I2C2 (climate_scl: PB10, climate_sda: PB11) standard [
            SHT3X at 0x44, SGP30 at 0x58,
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
            sensor: PA15,
            tach: PA0,
            contact: PB4,
            key: PC7,
            key2: PC15,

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
