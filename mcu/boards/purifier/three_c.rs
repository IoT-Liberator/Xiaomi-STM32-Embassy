//! Mi Air Purifier 3C. Key names identify the controls in the reference
//! applications. Gesture handling belongs to the product.
board! {
    revisions {
        /// Wiring observed with application 0006.
        #[cfg(any(full_catalogue, feature = "wiring-mb4"))]
        pub const MB4_BOARD;
        key: "mb4", id: "mb4 (provisional)", revision: Unknown,
        buttons {
            primary: PB14 ActiveLow pull Up key PowerMode,
            secondary: PB13 ActiveLow pull Up key Brightness,
        }

        /// Wiring observed with application 0012.
        #[cfg(any(full_catalogue, feature = "wiring-mb4a"))]
        pub const MB4A_BOARD;
        key: "mb4a", id: "mb4a (provisional)", revision: Unknown,
        buttons {
            primary: PB13 ActiveLow pull Up key Power,
            secondary: PB14 ActiveLow pull Up key Mode,
        }
    }
    processor: stm32f030::STM32F030C8 {
        marking: Unknown,
        oscillator: Internal, frequency: 48 MHz,
        // A checked SRAM word retains motor inhibition across warm resets.
        rtc: Disabled, reset: POWER_ON, retention: MotorLatch,
    }
    motor {
        drive: PB0 on TIM3 channel 3 ActiveHigh idle Low slew Unchanged,
        feedback: PA5 Rising no_pull,
        // SysTick cuts drive after 20 ms without a completed pass.
        // IWDG resets at 200 ms nominal even with interrupts masked.
        cutoff: SysTick with IWDG,
    }
    serial {
        // MCU TX drives out, RX listens. Both protocols use 8N1 with high idle.
        // Radio 115200 baud, particles 9600 baud.
        USART1 (tx: PB6, rx: PB7) radio pads Standard transfer DmaRx,
        USART2 (tx: PA2, rx: PA3) particle_sensor pads Standard {
            // Driven high throughout operation. Electrical function unconfirmed.
            control: PA8 initial High BeforeUart fixed,
        },
    }
    i2c {
        // Open-drain clock and bidirectional data.
        I2C2 (scl: PB10, sda: PB11) standard slew Unchanged internal_pullups true [
            EEPROM at 0x50,
        ],
    }
    panel {
        // Levels apply from the first transfer. The simulated panel samples on
        // rising edges. The chip, edge limits and any ninth-bit reply are unknown.
        // The driver checks for changes at 20 Hz and shifts one byte per pass.
        gpio msb_first {
            clock: PB8 output initial High idle High sample Rising,
            data: PB9 output initial High idle High,
            frame: data_falling_start data_rising_stop while_clock High,
            ninth_clock: drive_data Low,
        }
    }
    interlocks {
        door: PB12 open High pull Up,
    }
    buzzer {
        output: PA7 on TIM14 channel 1 Gate ActiveHigh idle Low initial Silent,
    }
    reserved {
        // Output with unknown electrical role.
        hold_low: PB2,
    }
}
