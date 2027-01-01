board! {
    /// Xiaomi Smart Air Purifier 4 Lite. Wiring observed with application 0058.
    pub const RMB1_BOARD;
    key: "rmb1", id: "rmb1 (provisional)", revision: Unknown,
    processor: stm32f030::STM32F030C8 {
        marking: Unknown,
        oscillator: Internal, frequency: 48 MHz,
        // A checked SRAM word retains motor inhibition across warm resets.
        rtc: Disabled, reset: POWER_ON, retention: MotorLatch,
    }
    motor {
        drive: PA4 on TIM14 channel 1 ActiveHigh idle Low slew Unchanged,
        feedback: PA6 Rising no_pull,
        // SysTick cuts drive after 20 ms without a completed pass.
        // IWDG resets at 200 ms nominal even with interrupts masked.
        cutoff: SysTick with IWDG,
    }
    serial {
        // MCU TX drives out, RX listens. Both protocols use 8N1 with high idle.
        // Radio 115200 baud, particles 9600 baud.
        USART2 (tx: PA2, rx: PA3) radio pads Standard transfer DmaRx,
        USART1 (tx: PA9, rx: PA10) particle_sensor pads Standard,
    }
    i2c {
        // Open-drain clock and bidirectional data on both buses.
        I2C1 (scl: PB8, sda: PB9) standard slew Unchanged internal_pullups true [
            EEPROM at 0x50,
        ],
        I2C2 (scl: PF6, sda: PF7) standard slew Unchanged internal_pullups true [
            // SHT4x-compatible exchange in simulation. Fitted part unconfirmed.
            SHT4X at 0x44 { wait: Ms10, all_ones: Reject },
        ],
    }
    panel {
        // The driver sets clock and data high before first asserting the strobe.
        // The simulated panel samples on rising edges. Chip and edge limits unknown.
        // The driver checks for changes at 20 Hz and shifts one byte per pass.
        gpio lsb_first {
            clock: PB7 output initial High idle High sample Rising,
            data: PB11 output initial High idle LastBit,
            strobe: PB10 output initial Low active_low idle High,
        }
    }
    interlocks {
        door: PB4 open High pull Up,
    }
    buttons {
        // Key functions observed in 0058. The product owns wake and lock gestures.
        primary: PB14 ActiveLow pull Up key Power,
        secondary: PB15 ActiveLow pull Up key Mode,
    }
    buzzer {
        output: PB1 on TIM3 channel 4 Gate ActiveHigh idle Low initial Silent,
    }
    reserved {
        // An external high avoids factory test in simulation. The MCU leaves
        // the pad untouched. Physical bias and strap function are unknown.
        normal_boot: PA11 input High,
    }
}
