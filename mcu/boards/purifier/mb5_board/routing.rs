pinout! {
    fan: TIM2, PA1, 2, ITR3,
    miio: USART1, particles: UART4,
    display: SPI2, DMA1_CH5, DMA1_CHANNEL5,
    i2c {
        storage: I2C1 (storage_scl: PB6, storage_sda: PB7) standard [
            EEPROM at 0x50, SHT4X at 0x44, RFID at 0x28,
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
            sensor: PA15,
            rail: PC3,
            tach: PA0,
            contact: PB4,
            lid: PD2,
            key: PB10,
            key2: PB11,
            key3: PC12,

            oled_cs: PB12,
            oled_sck: PB13,
            oled_mosi: PB15,
            oled_dc: PB14,
            oled_rst: PC6,
            rfid_rst: PB8,
            miio_rx: PA10,
            miio_tx: PA9,
            pm_rx: PC11,
            pm_tx: PC10,
        }
    }
}
