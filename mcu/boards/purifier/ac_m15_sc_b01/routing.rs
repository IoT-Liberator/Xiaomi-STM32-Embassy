pinout! {
    fan: TIM4, PB8, 3, ITR2,
    miio: UART4, particles: USART2,
    display: SPI2, DMA1_CH5, DMA1_CHANNEL5,
    i2c {
        storage: I2C2 (storage_scl: PB10, storage_sda: PB11) standard [
            EEPROM at 0x50, SHT4X at 0x44, RFID at 0x28,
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
            sensor: PA1,
            rail: PB5,
            buzzer_enable: PB14, // Supply enable, independent of the tone.
            tach: PB9,
            contact: PC4,
            lid: PA5,
            key: PB7,
            key2: PB6,
            key3: PB0,

            oled_cs: PB12,
            oled_sck: PB13,
            oled_mosi: PB15,
            oled_dc: PC6,
            oled_rst: PC7,
            rfid_rst: PB2,
            miio_rx: PC11,
            miio_tx: PC10,
            pm_rx: PA3,
            pm_tx: PA2,
        }
    }
}
