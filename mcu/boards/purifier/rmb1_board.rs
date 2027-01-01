board! {
    /// Xiaomi Smart Air Purifier 4 Lite. Wiring observed with application 0058.
    pub const RMB1_BOARD;
    key: "rmb1", id: "rmb1 (provisional)", revision: Unknown,
    processor: stm32f030::STM32F030C8 {
        marking: Unknown,
        oscillator: Internal, frequency: 48 MHz,
        rtc: Disabled, reset: POWER_ON, retention: MotorLatch,
    }
    motor {
        drive: PA4 on TIM14 channel 1 ActiveHigh slew Unchanged,
        feedback: PA6 Rising no_pull,
        cutoff: SysTick with IWDG,
    }
    serial {
        USART2 (tx: PA2, rx: PA3) radio pads Standard transfer DmaRx,
        USART1 (tx: PA9, rx: PA10) particle_sensor pads Standard,
    }
    i2c {
        I2C1 (scl: PB8, sda: PB9) standard slew Unchanged internal_pullups true [
            EEPROM at 0x50,
        ],
        I2C2 (scl: PF6, sda: PF7) standard slew Unchanged internal_pullups true [
            SHT4X at 0x44 { conversion: WholePercent },
        ],
    }
    panel {
        gpio lsb_first { clock: PB7, data: PB11, strobe: PB10 active_low }
    }
    interlocks {
        door: PB4 open High pull Up,
    }
    buttons {
        primary: PB14 ActiveLow pull Up,
        secondary: PB15 ActiveLow pull Up,
    }
    buzzer {
        output: PB1 on TIM3 channel 4 Gate initial Silent,
    }
    reserved {
        normal_boot: PA11 input High,
    }
}
