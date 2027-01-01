//! Mi Air Purifier 3C. The two assemblies exchange the two key connections.
board! {
    revisions {
        /// Mi Air Purifier 3C, combined power and mode key plus brightness key.
        #[cfg(any(full_catalogue, feature = "wiring-mb4"))]
        pub const MB4_BOARD;
        key: "mb4", id: "mb4 (provisional)", revision: Unknown,
        buttons {
            primary: PB14 ActiveLow pull Up,
            secondary: PB13 ActiveLow pull Up,
        }

        /// Mi Air Purifier 3C, separate power and mode keys.
        #[cfg(any(full_catalogue, feature = "wiring-mb4a"))]
        pub const MB4A_BOARD;
        key: "mb4a", id: "mb4a (provisional)", revision: Unknown,
        buttons {
            primary: PB13 ActiveLow pull Up,
            secondary: PB14 ActiveLow pull Up,
        }
    }
    processor: stm32f030::STM32F030C8 {
        marking: Unknown,
        oscillator: Internal, frequency: 48 MHz,
        rtc: Disabled, reset: POWER_ON, retention: MotorLatch,
    }
    motor {
        drive: PB0 on TIM3 channel 3 ActiveHigh slew Unchanged,
        feedback: PA5 Rising no_pull,
        cutoff: SysTick with IWDG,
    }
    serial {
        USART1 (tx: PB6, rx: PB7) radio pads Standard transfer DmaRx,
        USART2 (tx: PA2, rx: PA3) particle_sensor pads Standard {
            control: PA8 initial High BeforeUart fixed,
        },
    }
    i2c {
        I2C2 (scl: PB10, sda: PB11) standard slew Unchanged internal_pullups true [
            EEPROM at 0x50,
        ],
    }
    panel {
        gpio msb_first { clock: PB8, data: PB9 }
    }
    interlocks {
        door: PB12 open High pull Up,
    }
    buzzer {
        output: PA7 on TIM14 channel 1 Gate initial Silent,
    }
    reserved {
        hold_low: PB2,
    }
}
