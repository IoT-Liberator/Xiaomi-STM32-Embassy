pinout! {
    fan: TIM3, PB5, 2, ITR3,
    miio: USART1, particles: USART2,
    display: SPI2, DMA1_CH4, DMA1_STREAM4,
    i2c {
        storage: I2C1 (storage_scl: PB8, storage_sda: PB9) fast [
            EEPROM at 0x50, RFID at 0x28,
        ],
        // The gas address is probed. A fitted sensor is optional.
        climate: I2C3 (climate_scl: PA8, climate_sda: PC9) standard [
            SHT4X at 0x44, CKS05T at 0x15, GAS_PROBE at 0x58,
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
            sensor: PA0,
            rail: PD2,
            release: PC0,
            tach: PB4,
            contact: PA5,
            key: PA10,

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
