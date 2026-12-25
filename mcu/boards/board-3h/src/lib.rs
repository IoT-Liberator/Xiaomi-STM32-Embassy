//! Board support and target-independent flash layout.
#![no_std]
#![deny(unsafe_code)]
/// Air-quality LED PWM outputs.
#[cfg(feature = "hal")]
#[allow(unsafe_code)]
pub mod aqi_led;
/// Reset-persistent boot attempt record.
#[allow(unsafe_code)]
pub mod boot_attempt;
/// Buzzer PWM output.
#[cfg(feature = "hal")]
pub mod bus;
#[cfg(feature = "hal")]
#[allow(unsafe_code)]
pub mod buzzer;
/// Clock tree.
pub mod clocks;
/// Critical-section implementation and interrupt priority levels.
#[cfg(feature = "hal")]
#[allow(unsafe_code)]
pub mod critical;
/// Timers that stop while a debugger halts the core.
#[cfg(feature = "hal")]
pub mod debug_halt;
/// Fan timer divider calculation.
pub mod fan_clock;
/// Startup cleanup and register constants.
#[allow(unsafe_code)]
pub mod handoff;
/// Dedicated motor-supervisor timer.
pub mod sup_tick;
/// Stock update handover.
#[allow(unsafe_code)]
pub mod update_entry;
#[cfg(feature = "hal")]
pub mod watchdog;
/// Supervisor timer period in milliseconds.
#[cfg(feature = "hal")]
pub use sup_tick::SUPERVISOR_PERIOD_MS;

/// Stock-compatible STM32 flash layout.
pub mod flash_map {
    /// A contiguous flash region.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct Region {
        /// Start address.
        pub start: u32,
        /// Length in bytes.
        pub len: u32,
    }
    impl Region {
        /// Exclusive end address.
        pub const fn end(&self) -> u32 {
            self.start + self.len
        }
        /// Whether the complete range fits in this region.
        pub const fn contains(&self, start: u32, len: u32) -> bool {
            match (start.checked_add(len), self.start.checked_add(self.len)) {
                (Some(end), Some(region_end)) => start >= self.start && end <= region_end,
                _ => false,
            }
        }
    }
    /// MCU RAM.
    pub const RAM: Region = Region {
        start: 0x2000_0000,
        len: 256 * 1024,
    };
    /// RAM available to linker sections.
    pub const LINKED_RAM_LEN: u32 = RAM.len - super::boot_attempt::RECORD_RESERVED;
    /// Stock bootloader.
    pub const BOOTLOADER: Region = Region {
        start: 0x0800_0000,
        len: 32 * 1024,
    };
    /// Stock mode flag sector.
    pub const MODE_FLAG: Region = Region {
        start: 0x0800_8000,
        len: 16 * 1024,
    };
    /// Primary image slot, including header.
    pub const PRIMARY_SLOT: Region = Region {
        start: 0x0800_c000,
        len: 208 * 1024,
    };
    /// Stock image header length.
    pub const APP_HEADER_LEN: u32 = 512;
    /// Start of the application image: the vector table the stock bootloader selects. It is
    /// the start-up-only table (`EARLY` in `memory.x`).
    pub const APP_BASE: u32 = 0x0800_c200;
    /// Space reserved for the start-up table: one VTOR alignment unit.
    pub const EARLY_VECTORS_LEN: u32 = 512;
    /// Run-time vector table and code (`FLASH` in `memory.x`).
    pub const RUNTIME_BASE: u32 = APP_BASE + EARLY_VECTORS_LEN;

    /// Layout of a bootable primary slot image.
    pub const SLOT_LAYOUT: slot_image::Layout = slot_image::Layout {
        slot_base: PRIMARY_SLOT.start,
        vector_offset: APP_BASE - PRIMARY_SLOT.start,
        max_len: PRIMARY_SLOT.len,
        ram: 0x2000_0000..0x2004_0000,
    };
    /// Stock staging slot.
    pub const STAGING_SLOT: Region = Region {
        start: 0x0804_0000,
        len: 256 * 1024,
    };
    /// Maximum release application size. The primary slot holds 207.5 KiB after the
    /// header; the budget keeps 7.5 KiB of it free (the bench motor parameters fit in it).
    pub const APP_SIZE_BUDGET: u32 = 200 * 1024;
    const _: () = assert!(APP_SIZE_BUDGET <= PRIMARY_SLOT.len - APP_HEADER_LEN);
    const _: () = assert!(
        BOOTLOADER.end() == MODE_FLAG.start
            && MODE_FLAG.end() == PRIMARY_SLOT.start
            && PRIMARY_SLOT.end() == STAGING_SLOT.start
    );
    const _: () =
        assert!(BOOTLOADER.len + MODE_FLAG.len + PRIMARY_SLOT.len + STAGING_SLOT.len == 512 * 1024);
    const _: () = assert!(APP_BASE == PRIMARY_SLOT.start + APP_HEADER_LEN);
    // VTOR takes addresses aligned to the table size rounded up to a power of two (512).
    const _: () = assert!(APP_BASE.is_multiple_of(512) && RUNTIME_BASE.is_multiple_of(512));
}
/// Output lines that the stock firmware sets up at start-up. They are claimed and held at the
/// stock start-up level so that the attached parts see what they expect (PINMAP §3); the PM task
/// and the tag reader take over theirs, the others keep that level.
#[cfg(feature = "hal")]
pub struct IdleLines {
    /// PA15, PM sensor control line [V], high; a 1 s low pulse returns the header-0x43 sensor to
    /// its frame stream (bench 2026-12-04). Moved to the PM task.
    pub pm_ctl_a: embassy_stm32::gpio::Output<'static>,
    /// PC10, PM sensor control line [V], high.
    pub pm_ctl_b: embassy_stm32::gpio::Output<'static>,
    /// PB8, RFID reader reset: high at start, then held low by the tag reader (`rfid.rs`).
    pub rfid_reset: embassy_stm32::gpio::Output<'static>,
    /// PB9, role unknown [?], high.
    pub pb9: embassy_stm32::gpio::Output<'static>,
}
/// OLED panel lines (PINMAP rows PB12–PB15, PC6, SPI2).
#[cfg(feature = "hal")]
pub struct OledBus {
    /// SPI2 master, transmit only: PB13 SCK, PB15 MOSI, mode 0, 7 MHz (PCLK1 / 4) as stock.
    /// Blocking: the pinned simulator has no transmit DMA request for SPI2.
    pub spi: embassy_stm32::spi::Spi<
        'static,
        embassy_stm32::mode::Blocking,
        embassy_stm32::spi::mode::Master,
    >,
    /// PB12, chip select [V], high (deselected).
    pub cs: embassy_stm32::gpio::Output<'static>,
    /// PB14, data/command [V]: high for data.
    pub dc: embassy_stm32::gpio::Output<'static>,
    /// PC6, reset [C], low (held in reset) until the display task releases it.
    pub reset: embassy_stm32::gpio::Output<'static>,
}
/// OLED SPI clock, as stock.
pub const OLED_SPI_HZ: u32 = 7_000_000;
/// OLED reset pulse and the wait after it, in milliseconds: well above the controller's
/// minimum (100 µs low, then ready).
pub const OLED_RESET_MS: u64 = 1;
/// Wait after releasing the OLED reset before the first command, in milliseconds.
pub const OLED_RESET_WAIT_MS: u64 = 10;
/// Button timings, provisional debounce and hold intervals.
pub const BUTTON: purifier_core::button::ButtonConfig = purifier_core::button::ButtonConfig {
    debounce_ms: 30,
    long_press_ms: 1500,
};
/// Buzzer tone, as the stock firmware plays it.
pub const BUZZER_TONE_HZ: u32 = 3_100;
/// Placeholder pattern durations; bench validation is required.
pub const BEEP: purifier_core::beep::BeepConfig = purifier_core::beep::BeepConfig {
    chirp_ms: 60,
    identify_on_ms: 500,
    identify_off_ms: 500,
};
/// Button sampling period in milliseconds.
pub const BUTTON_POLL_MS: u64 = 10;
/// Button active-low polarity is inferred [V] and requires bench confirmation.
pub const BUTTON_ACTIVE_LOW: bool = true;
/// Back button identifier on the host link (key 1 of the input specification).
pub const BUTTON_ID: u8 = 1;
/// Touch key identifier on the host link (key 0 of the input specification).
pub const TOUCH_ID: u8 = 0;
/// Touch controller 7-bit I2C address on I2C3.
pub const TOUCH_ADDR: u8 = 0x10;
/// Touch controller status register; bit 0 set while the key is touched.
pub const TOUCH_STATUS_REG: u8 = 0x15;
/// Touch status poll period while the key is held, in milliseconds.
pub const TOUCH_POLL_MS: u64 = 50;
/// Touch I2C bus timeout in milliseconds.
pub const TOUCH_BUS_TIMEOUT_MS: u32 = 5;
/// Touch qualification: a held key is a long press after two seconds (stock: power).
pub const TOUCH: purifier_core::button::ButtonConfig = purifier_core::button::ButtonConfig {
    debounce_ms: 0,
    long_press_ms: 2_000,
};

/// Quiet interval used as the standstill heuristic.
pub const STANDSTILL_QUIET_MS: u32 = 500;

/// Tach pulses per revolution in the stock speed scale. v17 counts the FG pulses of ten
/// 500 ms timer ticks (`0x0800CBE8`, period set at `0x0800CDEE`) and stores pulses × 4 / 5 as
/// `Motor1_Speed` (`0x0800CC44`), so its speed is four times the pulse rate: 15 pulses per
/// revolution in the meter's formula. On the bench the FG rate matches the clock (97 Hz → about
/// 97 pulses/s), which agrees with the stock setpoints of four rpm per clock Hz.
pub const TACH_PULSES_PER_REV: u32 = 15;
/// Stock speed units per fan-clock Hz: the EEPROM setpoints are rpm, the clock is a quarter
/// (390 rpm → 97 Hz).
pub const RPM_PER_HZ: u16 = 4;

/// Particle reading expiry interval.
pub const PM_STALE_MS: core::num::NonZeroU32 = match core::num::NonZeroU32::new(5000) {
    Some(value) => value,
    None => core::num::NonZeroU32::MIN,
};

/// T/RH polling interval, configured board value.
pub const TH_POLL_MS: u32 = 1000;
/// T/RH freshness timeout, configured board value.
pub const TH_STALE_MS: core::num::NonZeroU32 = match core::num::NonZeroU32::new(5000) {
    Some(value) => value,
    None => core::num::NonZeroU32::MIN,
};
/// T/RH bus timeout, configured board value.
pub const TH_BUS_TIMEOUT_MS: u32 = 5;

/// Complete verified EEPROM load attempts at start-up, configured board value.
pub const NV_LOAD_ATTEMPTS: u8 = 3;
/// Pause between failed EEPROM load attempts, configured board value.
pub const NV_RETRY_MS: u32 = 100;

/// Continuous closed samples needed before allowing a start.
pub const DOOR_CLOSE_STABLE_MS: core::num::NonZeroU32 = match core::num::NonZeroU32::new(50) {
    Some(value) => value,
    None => core::num::NonZeroU32::MIN,
};

/// Maximum gap between door samples during qualification.
pub const DOOR_MAX_SAMPLE_GAP_MS: core::num::NonZeroU32 = match core::num::NonZeroU32::new(20) {
    Some(value) => value,
    None => core::num::NonZeroU32::MIN,
};

/// Why the MCU started, from `RCC_CSR` (RM0402 §6.3.21), in the MIIO 15:6 numbering: 3 a
/// watchdog, 1 a software reset, 0 power-on, brown-out or the reset pin. Clears the flags so the
/// next start reads its own cause.
#[cfg(feature = "hal")]
#[must_use]
pub fn take_reset_cause() -> u8 {
    const RMVF: u32 = 1 << 24;
    const BOR_OR_POR: u32 = (1 << 25) | (1 << 27);
    const SOFTWARE: u32 = 1 << 28;
    const WATCHDOG: u32 = (1 << 29) | (1 << 30);
    let rcc = embassy_stm32::pac::RCC;
    let flags = rcc.csr().read().0;
    rcc.csr().modify(|r| r.0 |= RMVF);
    if flags & WATCHDOG != 0 {
        3
    } else if flags & BOR_OR_POR == 0 && flags & SOFTWARE != 0 {
        1
    } else {
        0
    }
}

/// Motor parameters (owner, 2026-12-04), derived from stock
/// behaviour: the fan clock is a quarter of the speed in rpm. The lowest stock
/// speed (Sleep, 390 rpm) is the minimum and the stall threshold, so a missing tach stops the
/// motor at every speed; the maximum is the stock EEPROM limit of 2200 rpm. Start-up grace and
/// stall window are wide because the motor's spin-up time is unknown. A stall stops the motor,
/// retries twice and then latches until the fan is restarted from the fault screen.
#[must_use]
pub const fn motor_params() -> purifier_core::MotorParamsRaw {
    purifier_core::MotorParamsRaw {
        min_run_hz: STOCK_SLEEP_HZ,
        max_hz: 550,
        stall_threshold_hz: STOCK_SLEEP_HZ,
        spinup_grace_ms: 5_000,
        stall_window_ms: 2_000,
        retry_backoff_ms: 10_000,
        max_retries: 2,
        healthy_reset_ms: 30_000,
        min_change_interval_ms: 500,
    }
}

/// Fan clock frequencies of the stock firmware (TIM5 output, Hz), per favorite level 0..=14.
/// The fan clock is a quarter of the motor speed in rpm. Sleep, manual and maximum favorite
/// speeds are per-unit settings kept in the EEPROM (300..=2200 rpm); these are the values of the
/// reference unit.
pub const STOCK_FAVORITE_HZ: [u16; purifier_core::FAVORITE_LEVELS] = [
    97, 165, 192, 300, 312, 325, 340, 352, 377, 390, 400, 425, 475, 495, 537,
];
/// Stock fan clock for manual levels 1, 2 and 3 (Hz).
pub const STOCK_MANUAL_HZ: [u16; 3] = [192, 400, 475];
/// Stock fan clock in Sleep mode, and in Auto while the air is clean (Hz).
pub const STOCK_SLEEP_HZ: u16 = 97;
/// Stock PM2.5 band limits (µg/m³, upper bound inclusive): bands 0..=5. The second limit is a
/// per-unit EEPROM setting (36..=114). Bands 0-1, 2-3 and 4-5 light the three AQI LEDs.
pub const STOCK_PM25_BANDS: [u16; 5] = [35, 75, 115, 150, 250];
/// Stock Auto fan clock per PM2.5 band 0..=5 (Hz): sleep, level 1, an Auto-only speed, level 2,
/// level 3 and the maximum favorite speed.
pub const STOCK_AUTO_HZ: [u16; purifier_core::AUTO_STEPS] = [97, 192, 325, 400, 475, 537];

/// Stock Auto fan clock from 21 to 35 µg/m³, not a setting of the unit (Hz).
pub const STOCK_AUTO_LOW_HZ: u16 = 165;

/// The stock speed table of the reference unit. Stock enters a band above its lower limit, so
/// each step starts one above the previous band's limit. Auto without a PM2.5 reading runs at
/// the sleep speed.
#[must_use]
pub const fn speed_table() -> purifier_core::SpeedTableRaw {
    use purifier_core::{AutoStep, SpeedTableRaw};
    let [b0, b1, b2, b3, b4] = STOCK_PM25_BANDS;
    let [h0, h1, h2, h3, h4, h5] = STOCK_AUTO_HZ;
    SpeedTableRaw {
        manual_hz: STOCK_MANUAL_HZ,
        sleep_hz: STOCK_SLEEP_HZ,
        favorite_hz: STOCK_FAVORITE_HZ,
        auto_steps: [
            AutoStep {
                pm25_at_least: 0,
                hz: h0,
            },
            AutoStep {
                pm25_at_least: b0.saturating_add(1),
                hz: h1,
            },
            AutoStep {
                pm25_at_least: b1.saturating_add(1),
                hz: h2,
            },
            AutoStep {
                pm25_at_least: b2.saturating_add(1),
                hz: h3,
            },
            AutoStep {
                pm25_at_least: b3.saturating_add(1),
                hz: h4,
            },
            AutoStep {
                pm25_at_least: b4.saturating_add(1),
                hz: h5,
            },
        ],
        auto_hysteresis: 0,
        auto_low_hz: Some(STOCK_AUTO_LOW_HZ),
        auto_no_reading_hz: STOCK_SLEEP_HZ,
    }
}

/// Start-up settings before, or without, a recognised EEPROM image; also what a factory reset
/// restores (`app-3h/src/control.rs`).
#[must_use]
pub const fn boot_settings() -> purifier_core::Settings {
    purifier_core::Settings {
        power: true,
        mode: purifier_core::Mode::Auto,
        fan_level: 1,
        favorite_level: 0,
        child_lock: false,
        buzzer: true,
        brightness: 2,
    }
}

#[cfg(feature = "hal")]
embassy_stm32::bind_interrupts!(struct Irqs {
    USART1 => embassy_stm32::usart::BufferedInterruptHandler<embassy_stm32::peripherals::USART1>;
    USART6 => embassy_stm32::usart::BufferedInterruptHandler<embassy_stm32::peripherals::USART6>;
    EXTI0 => embassy_stm32::exti::InterruptHandler<embassy_stm32::interrupt::typelevel::EXTI0>;
    EXTI4 => embassy_stm32::exti::InterruptHandler<embassy_stm32::interrupt::typelevel::EXTI4>;
    EXTI9_5 => embassy_stm32::exti::InterruptHandler<embassy_stm32::interrupt::typelevel::EXTI9_5>;
});

/// Initialized board peripherals.
#[cfg(feature = "hal")]
pub struct Board {
    /// Dedicated supervisor cadence.
    pub sup_tick: sup_tick::SupTick,
    /// Interrupt-driven host link on USART1 PA9/PA10.
    pub link_uart: embassy_stm32::usart::BufferedUart<'static>,
    /// PM sensor UART: PA12 RX and PA11 TX, PINMAP rows PA12 and PA11 [C].
    /// TX carries the identity requests to a header-0x43 sensor (`app-3h/src/pm.rs`).
    pub pm_uart: embassy_stm32::usart::BufferedUart<'static>,
    /// I2C1 on PB6/PB7 (PINMAP [C]): AF4 open-drain with pull-ups, 100 kHz.
    /// The bus also carries the settings EEPROM at 0x50 and the filter tag reader.
    /// Blocking mode avoids DMA, which the pinned simulator does not model. Transfers use no
    /// interrupt; `init` masks the two I2C1 lines again after the HAL enabled them.
    pub th_i2c: bus::Bus,
    /// I2C3 for the touch controller: SCL PA8, SDA PC9, AF4 with pull-ups, 100 kHz, blocking
    /// with a bus timeout (an absent controller ends each transfer in an error, never a hang).
    pub touch_i2c: bus::Bus,
    /// Touch controller interrupt on PC7, rising edge, no internal pull.
    pub touch_irq: embassy_stm32::exti::ExtiInput<'static, embassy_stm32::mode::Async>,
    /// Lines held at their stock start-up level.
    pub idle: IdleLines,
    /// OLED panel.
    pub oled: OledBus,
    /// Fan clock on PA1.
    pub fan_clock: fan_clock::FanClock,
    /// TIM8 channel 3 buzzer.
    pub buzzer: buzzer::Buzzer,
    /// Door input on PB4, high means open.
    pub door: embassy_stm32::exti::ExtiInput<'static, embassy_stm32::mode::Async>,
    /// Polled button input on PC12, with no internal pull [C].
    pub button: embassy_stm32::gpio::Input<'static>,
    /// Tachometer input on PA0.
    pub tach: embassy_stm32::exti::ExtiInput<'static, embassy_stm32::mode::Async>,
    /// The three air-quality LEDs (PA6, PA7, PB0).
    pub aqi_leds: aqi_led::AqiLeds,
}
/// Bring up the stock clock tree ([`clocks`]) and the board peripherals.
#[cfg(feature = "hal")]
pub fn init() -> Board {
    use embassy_stm32::gpio::{Level, Output, Speed};
    let p = embassy_stm32::init(clocks::config());
    let tx = cortex_m::singleton!(: [u8; 1024] = [0; 1024]).unwrap();
    let rx = cortex_m::singleton!(: [u8; 1024] = [0; 1024]).unwrap();
    // MIIO link: 115200 8N1, no flow control, as the stock firmware and the ESP32 use it.
    let mut config = embassy_stm32::usart::Config::default();
    config.baudrate = 115_200;
    config.data_bits = embassy_stm32::usart::DataBits::DataBits8;
    config.parity = embassy_stm32::usart::Parity::ParityNone;
    config.stop_bits = embassy_stm32::usart::StopBits::STOP1;
    config.eager_reads = Some(1);
    let link_uart =
        embassy_stm32::usart::BufferedUart::new(p.USART1, p.PA10, p.PA9, tx, rx, Irqs, config)
            .unwrap();
    let pm_tx = cortex_m::singleton!(: [u8; 16] = [0; 16]).unwrap();
    let pm_rx = cortex_m::singleton!(: [u8; 128] = [0; 128]).unwrap();
    let mut pm_config = embassy_stm32::usart::Config::default();
    pm_config.baudrate = 9600;
    pm_config.data_bits = embassy_stm32::usart::DataBits::DataBits8;
    pm_config.parity = embassy_stm32::usart::Parity::ParityNone;
    pm_config.stop_bits = embassy_stm32::usart::StopBits::STOP1;
    pm_config.eager_reads = Some(1);
    let pm_uart = embassy_stm32::usart::BufferedUart::new(
        p.USART6, p.PA12, p.PA11, pm_tx, pm_rx, Irqs, pm_config,
    )
    .unwrap();
    let mut th_config = embassy_stm32::i2c::Config::default();
    th_config.frequency = embassy_stm32::time::Hertz::khz(100);
    th_config.timeout = embassy_time::Duration::from_millis(u64::from(TH_BUS_TIMEOUT_MS));
    th_config.scl_pullup = true;
    th_config.sda_pullup = true;
    let th_i2c = embassy_stm32::i2c::I2c::new_blocking(p.I2C1, p.PB6, p.PB7, th_config);
    // The HAL enables both I2C1 lines although blocking transfers never use them and no handler
    // is bound: a stray request would end in the unhandled-interrupt fault stop. Keep them off.
    cortex_m::peripheral::NVIC::mask(embassy_stm32::interrupt::I2C1_EV);
    cortex_m::peripheral::NVIC::mask(embassy_stm32::interrupt::I2C1_ER);
    let mut touch_config = embassy_stm32::i2c::Config::default();
    touch_config.frequency = embassy_stm32::time::Hertz::khz(100);
    touch_config.timeout = embassy_time::Duration::from_millis(u64::from(TOUCH_BUS_TIMEOUT_MS));
    touch_config.scl_pullup = true;
    touch_config.sda_pullup = true;
    let touch_i2c = embassy_stm32::i2c::I2c::new_blocking(p.I2C3, p.PA8, p.PC9, touch_config);
    // As for I2C1: blocking transfers use no interrupt, so keep the lines off.
    cortex_m::peripheral::NVIC::mask(embassy_stm32::interrupt::I2C3_EV);
    cortex_m::peripheral::NVIC::mask(embassy_stm32::interrupt::I2C3_ER);
    use embassy_stm32::pac;
    let th_i2c = bus::new(
        th_i2c,
        pac::I2C1,
        (pac::GPIOB, 6),
        (pac::GPIOB, 7),
        TH_BUS_TIMEOUT_MS,
    );
    let touch_i2c = bus::new(
        touch_i2c,
        pac::I2C3,
        (pac::GPIOA, 8),
        (pac::GPIOC, 9),
        TOUCH_BUS_TIMEOUT_MS,
    );
    let idle = IdleLines {
        pm_ctl_a: Output::new(p.PA15, Level::High, Speed::Low),
        pm_ctl_b: Output::new(p.PC10, Level::High, Speed::Low),
        rfid_reset: Output::new(p.PB8, Level::High, Speed::Low),
        pb9: Output::new(p.PB9, Level::High, Speed::Low),
    };
    let mut oled_config = embassy_stm32::spi::Config::default();
    oled_config.frequency = embassy_stm32::time::Hertz(OLED_SPI_HZ);
    oled_config.mode = embassy_stm32::spi::MODE_0;
    let oled = OledBus {
        spi: embassy_stm32::spi::Spi::new_blocking_txonly(p.SPI2, p.PB13, p.PB15, oled_config),
        cs: Output::new(p.PB12, Level::High, Speed::Low),
        dc: Output::new(p.PB14, Level::High, Speed::Low),
        reset: Output::new(p.PC6, Level::Low, Speed::Low),
    };
    Board {
        idle,
        oled,
        th_i2c,
        touch_i2c,
        touch_irq: embassy_stm32::exti::ExtiInput::new(
            p.PC7,
            p.EXTI7,
            embassy_stm32::gpio::Pull::None,
            Irqs,
        ),
        buzzer: buzzer::Buzzer::new(p.TIM8, p.PC8),
        aqi_leds: aqi_led::AqiLeds::new((p.TIM3, p.TIM13, p.TIM14), (p.PA6, p.PA7, p.PB0)),
        button: embassy_stm32::gpio::Input::new(p.PC12, embassy_stm32::gpio::Pull::None),
        pm_uart,
        sup_tick: sup_tick::SupTick::new(p.TIM4),
        link_uart,
        fan_clock: fan_clock::FanClock::new(p.TIM5, p.PA1),
        door: embassy_stm32::exti::ExtiInput::new(
            p.PB4,
            p.EXTI4,
            embassy_stm32::gpio::Pull::None,
            Irqs,
        ),
        tach: embassy_stm32::exti::ExtiInput::new(
            p.PA0,
            p.EXTI0,
            embassy_stm32::gpio::Pull::None,
            Irqs,
        ),
    }
}
#[cfg(test)]
mod tests {
    use super::flash_map::*;
    #[test]
    fn slot_layout_matches_memory_map() {
        assert_eq!(SLOT_LAYOUT.slot_base, PRIMARY_SLOT.start);
        assert_eq!(SLOT_LAYOUT.vector_offset, APP_BASE - PRIMARY_SLOT.start);
        assert_eq!(SLOT_LAYOUT.max_len, PRIMARY_SLOT.len);
        assert_eq!(SLOT_LAYOUT.ram, 0x2000_0000..0x2004_0000);
        assert!(
            include_str!("../memory.x").contains("RAM : ORIGIN = 0x20000000, LENGTH = 256K - 16")
        );
    }
    #[test]
    fn stock_speeds_are_ordered_like_the_stock_cycle() {
        assert!(super::STOCK_FAVORITE_HZ.windows(2).all(|w| w[0] <= w[1]));
        assert!(super::STOCK_MANUAL_HZ.windows(2).all(|w| w[0] < w[1]));
        // Manual levels 1 and 3 run at favorite levels 2 and 12; sleep at favorite level 0.
        assert_eq!(super::STOCK_MANUAL_HZ[0], super::STOCK_FAVORITE_HZ[2]);
        assert_eq!(super::STOCK_MANUAL_HZ[2], super::STOCK_FAVORITE_HZ[12]);
        assert_eq!(super::STOCK_SLEEP_HZ, super::STOCK_FAVORITE_HZ[0]);
    }
    #[test]
    fn hardware_motor_params_validate_and_fit_the_stock_table() {
        let motor = purifier_core::MotorParams::new(super::motor_params()).unwrap();
        assert!(purifier_core::SpeedTable::new(super::speed_table(), motor).is_some());
        // The stall threshold covers the lowest stock speed.
        assert!(motor.stall_threshold_hz() <= super::STOCK_SLEEP_HZ);
        assert!(
            super::STOCK_FAVORITE_HZ
                .iter()
                .all(|&hz| hz <= motor.max_hz())
        );
    }
    #[test]
    fn stock_table_validates_and_bands_follow_the_stock_limits() {
        let motor = purifier_core::MotorParams::new(super::motor_params()).unwrap();
        let table = purifier_core::SpeedTable::new(super::speed_table(), motor).unwrap();
        let settings = super::boot_settings();
        let mut ctl = purifier_core::Controller::new(settings, Some(table));
        let cases = [
            (None, 97),
            (Some(0), 97),
            (Some(20), 97),
            (Some(21), 165),
            (Some(35), 165),
            (Some(36), 165),
            (Some(43), 192),
            (Some(67), 192),
            (Some(68), 165),
            (Some(76), 192),
            (Some(83), 325),
            (Some(107), 325),
            (Some(123), 400),
            (Some(142), 400),
            (Some(158), 475),
            (Some(242), 475),
            (Some(258), 537),
            (Some(999), 537),
        ];
        for (pm, hz) in cases {
            let mut fresh = purifier_core::Controller::new(settings, Some(table));
            assert_eq!(fresh.demand_hz(0, pm), hz, "pm {pm:?}");
        }
        assert_eq!(ctl.demand_hz(0, Some(258)), 537);
    }

    /// PM2.5 before and after, with the speed before and after on the original. In the
    /// marked places the original keeps the speed it had, and ours is the second value.
    #[test]
    fn auto_ends_a_change_one_step_early_near_a_limit() {
        let motor = purifier_core::MotorParams::new(super::motor_params()).unwrap();
        let table = purifier_core::SpeedTable::new(super::speed_table(), motor).unwrap();
        let same = |hz: u16| (hz, hz);
        let air = [
            6, 15, 24, 31, 35, 40, 45, 72, 78, 92, 112, 117, 135, 147, 153, 198, 245, 252, 304,
        ];
        for (from, before, after) in [
            (
                6,
                97,
                [
                    same(97),
                    same(97),
                    same(165),
                    same(165),
                    same(165),
                    (97, 165),
                    same(192),
                    (97, 165),
                    same(192),
                    same(325),
                    same(192),
                    same(325),
                    same(400),
                    same(325),
                    same(400),
                    same(475),
                    same(400),
                    same(475),
                    same(537),
                ],
            ),
            (
                30,
                165,
                [
                    same(97),
                    same(165),
                    same(165),
                    same(165),
                    same(165),
                    same(165),
                    same(192),
                    same(165),
                    same(192),
                    same(325),
                    same(192),
                    same(325),
                    same(400),
                    same(325),
                    same(400),
                    same(475),
                    same(400),
                    same(475),
                    same(537),
                ],
            ),
            (
                50,
                192,
                [
                    same(97),
                    (192, 165),
                    same(165),
                    same(165),
                    same(165),
                    same(192),
                    same(192),
                    same(192),
                    same(192),
                    same(325),
                    same(192),
                    same(325),
                    same(400),
                    same(325),
                    same(400),
                    same(475),
                    same(400),
                    same(475),
                    same(537),
                ],
            ),
            (
                92,
                325,
                [
                    same(97),
                    (325, 165),
                    same(165),
                    same(165),
                    same(165),
                    same(325),
                    same(192),
                    same(325),
                    same(325),
                    same(325),
                    same(325),
                    same(325),
                    same(400),
                    same(325),
                    same(400),
                    same(475),
                    same(400),
                    same(475),
                    same(537),
                ],
            ),
            (
                135,
                400,
                [
                    same(97),
                    (400, 165),
                    same(165),
                    same(165),
                    same(165),
                    same(325),
                    same(192),
                    same(325),
                    same(400),
                    same(325),
                    same(400),
                    same(400),
                    same(400),
                    same(400),
                    same(400),
                    same(475),
                    same(400),
                    same(475),
                    same(537),
                ],
            ),
            (
                198,
                475,
                [
                    same(97),
                    (475, 165),
                    same(165),
                    same(165),
                    same(165),
                    same(325),
                    same(192),
                    same(325),
                    same(400),
                    same(325),
                    same(400),
                    same(475),
                    same(400),
                    same(475),
                    same(475),
                    same(475),
                    same(475),
                    same(475),
                    same(537),
                ],
            ),
            (
                304,
                537,
                [
                    same(97),
                    (537, 165),
                    same(165),
                    same(165),
                    same(165),
                    same(325),
                    same(192),
                    same(325),
                    same(400),
                    same(325),
                    same(400),
                    same(475),
                    same(400),
                    same(475),
                    same(537),
                    same(475),
                    same(537),
                    same(537),
                    same(537),
                ],
            ),
        ] {
            for (pm, (_original, ours)) in air.into_iter().zip(after) {
                let mut ctl = purifier_core::Controller::new(super::boot_settings(), Some(table));
                assert_eq!(ctl.demand_hz(0, Some(from)), before);
                // It looks again after ten seconds.
                assert_eq!(ctl.demand_hz(9_999, Some(pm)), before);
                assert_eq!(ctl.demand_hz(10_000, Some(pm)), ours, "{from} to {pm}");
            }
        }
        // Between 11 and 20 the fan does not hunt: up from the lowest speed only above,
        // and down from the next only below.
        for (from, hz) in [(6, 97), (30, 165)] {
            let mut ctl = purifier_core::Controller::new(super::boot_settings(), Some(table));
            for (now, pm) in [(0, from), (20_000, 11), (40_000, 20), (60_000, 15)] {
                assert_eq!(ctl.demand_hz(now, Some(pm)), hz);
            }
        }
    }
    fn region(name: &str) -> (u32, &'static str) {
        let line = include_str!("../memory.x")
            .lines()
            .find(|l| l.trim_start().starts_with(name))
            .expect(name);
        let (_, rest) = line.split_once("ORIGIN = ").expect("origin");
        let (origin, length) = rest.split_once(", LENGTH = ").expect("length");
        (
            u32::from_str_radix(origin.trim_start_matches("0x"), 16).expect("hex"),
            length.trim(),
        )
    }
    #[test]
    fn memory_map_matches() {
        let (origin, length) = region("EARLY");
        assert_eq!(origin, APP_BASE);
        assert_eq!(length.parse::<u32>().expect("bytes"), EARLY_VECTORS_LEN);
        let (origin, length) = region("FLASH");
        assert_eq!(origin, RUNTIME_BASE);
        let (kib, subtract) = length.split_once("K - ").expect("length expression");
        assert_eq!(
            kib.parse::<u32>().expect("KiB") * 1024 - subtract.parse::<u32>().expect("bytes"),
            PRIMARY_SLOT.end() - RUNTIME_BASE
        );
        let (origin, length) = region("RAM");
        assert_eq!(origin, RAM.start);
        assert_eq!(
            {
                let (k, n) = length.split_once("K - ").unwrap();
                k.parse::<u32>().unwrap() * 1024 - n.parse::<u32>().unwrap()
            },
            LINKED_RAM_LEN
        );
        assert_eq!(origin + LINKED_RAM_LEN, super::boot_attempt::RECORD_ADDR);
        assert_eq!(
            super::boot_attempt::RECORD_ADDR + super::boot_attempt::RECORD_RESERVED,
            RAM.end()
        );
    }
}
