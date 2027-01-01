pinout! {
    fan: TIM5, PA1, 2, ITR2,
    miio: USART1, particles: USART6,
    display: SPI2, DMA1_CH4, DMA1_STREAM4,
    i2c {
        // FT24C64A, an SHT3x-compatible sensor and a reader whose
        // version response matches the CLRC663 family.
        storage: I2C1 (storage_scl: PB6, storage_sda: PB7) standard [
            EEPROM at 0x50, SHT3X at 0x44, RFID at 0x28,
        ],
        touch: I2C3 (touch_scl: PA8, touch_sda: PC9) standard [
            TOUCH at 0x10,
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
            sensor: PA15,
            sensor_aux: PC10,
            idle_high: PB9,
            tach: PA0,
            contact: PB4,
            key: PC7,
            rear_button: PC12,
            oled_cs: PB12,
            oled_sck: PB13,
            oled_mosi: PB15,
            oled_dc: PB14,
            oled_rst: PC6,
            rfid_rst: PB8,
            miio_rx: PA10,
            miio_tx: PA9,
            pm_rx: PA12,
            pm_tx: PA11,
            red_timer: TIM3,
            green_timer: TIM13,
            orange_timer: TIM14,
            green: PA6,
            orange: PA7,
            red: PB0,
        }
    }
}
