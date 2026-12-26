//! Xiaomi 3H (AC-M6-B01). The pin map is in `init` below. The 3H gives
//! independent peripherals to tasks in `apps/purifier/src/runtime/mb3.rs`.
//! For the motor, TIM4 gates TIM5 via ITR2. See `mb3/fan_clock.rs`.
//! Its bootloader retains a slot header and a reset-persistent attempt record.
#[cfg(feature = "hal")]
use crate::{Oled, shared::i2c, sup_tick};

#[cfg(feature = "mb3")]
#[allow(unsafe_code)]
pub mod aqi_led;
#[allow(unsafe_code)]
pub mod boot_attempt;
#[cfg(feature = "mb3")]
#[allow(unsafe_code)]
pub mod buzzer;
pub mod clocks;
#[cfg(feature = "mb3")]
mod contacts;
#[cfg(feature = "mb3")]
pub use contacts::{DoorInput, TouchInput, take_pulses};
pub mod fan_clock;
#[allow(unsafe_code)]
pub mod handoff;
#[allow(unsafe_code)]
pub mod update_entry;
#[cfg(feature = "mb3")]
pub mod watchdog;

/// Stock-compatible STM32 flash layout.
pub mod flash_map;
/// Output lines that the stock firmware sets up at start-up. They are claimed and held at the
/// stock start-up level so that the attached parts see what they expect
/// (`docs/PINMAP_AC-M6-B01.md`). The PM task and the tag reader take over theirs, the others
/// keep that level.
#[cfg(feature = "hal")]
pub struct IdleLines {
    /// PA15, control line of the particle sensor, high. A low pulse of 1 s returns the
    /// header-0x43 sensor to its frame stream. Moved to the PM task.
    pub pm_ctl_a: embassy_stm32::gpio::Output<'static>,
    /// PC10, second control line of the particle sensor (inferred), high.
    pub pm_ctl_b: embassy_stm32::gpio::Output<'static>,
    /// PB8, RFID reader reset: high at start, then held low by the tag reader (`rfid.rs`).
    pub rfid_reset: embassy_stm32::gpio::Output<'static>,
    /// PB9, high. What it drives is unknown.
    pub pb9: embassy_stm32::gpio::Output<'static>,
}
/// OLED panel lines.
#[cfg(feature = "hal")]
pub struct OledBus {
    /// SPI2 PB13/PB15, DMA1 stream 4. PB12 selects the display and PB14 selects data.
    pub panel: Oled,
    /// PC6, reset, low (held in reset) until the display task releases it.
    pub reset: embassy_stm32::gpio::Output<'static>,
}
/// OLED SPI clock, as stock.
pub const OLED_SPI_HZ: u32 = 7_000_000;
/// OLED reset pulse and the wait after it, in milliseconds: well above the controller's
/// minimum (100 µs low, then ready).
pub const OLED_RESET_MS: u64 = 1;
/// Wait after releasing the OLED reset before the first command, in milliseconds.
pub const OLED_RESET_WAIT_MS: u64 = 10;
/// Debounce and hold times of the rear button.
pub const BUTTON: purifier_core::button::ButtonConfig = purifier_core::button::ButtonConfig {
    debounce_ms: 30,
    long_press_ms: 1500,
};
/// Buzzer tone, as the stock firmware plays it.
pub const BUZZER_TONE_HZ: u32 = 3_100;
/// Length of the key tone.
pub const BEEP: purifier_core::beep::BeepConfig = purifier_core::beep::BeepConfig { chirp_ms: 60 };
/// Button sampling period in milliseconds.
pub const BUTTON_POLL_MS: u64 = 10;
/// The rear button pulls its line low. Inferred from the original firmware, not measured.
pub const BUTTON_ACTIVE_LOW: bool = true;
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

/// Tach pulses per revolution in the stock speed scale. v17 counts the FG pulses of ten
/// 500 ms timer ticks (`0x0800CBE8`, period set at `0x0800CDEE`) and stores pulses × 4 / 5 as
/// `Motor1_Speed` (`0x0800CC44`), so its speed is four times the pulse rate: 15 pulses per
/// revolution in the meter's formula. On a 3H the FG rate matches the clock (97 Hz → about
/// 97 pulses/s), which agrees with the stock setpoints of four rpm per clock Hz.
pub const TACH_PULSES_PER_REV: u32 = purifier_profiles::motor::MB3.pulses_per_rev;
/// Stock speed units per fan-clock Hz: the EEPROM setpoints are rpm, the clock is a quarter
/// (390 rpm → 97 Hz).
pub const RPM_PER_HZ: u16 = purifier_core::profile::Rpm::RPM_PER_HZ;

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

mod speeds;
pub use speeds::*;

/// The 3H starts off without a recognised image and also powers off at factory reset.
#[must_use]
pub const fn boot_settings() -> purifier_core::Settings {
    purifier_core::Settings::FACTORY
}

#[cfg(feature = "hal")]
embassy_stm32::bind_interrupts!(struct Irqs {
    DMA1_STREAM4 => embassy_stm32::dma::InterruptHandler<embassy_stm32::peripherals::DMA1_CH4>;
    USART1 => embassy_stm32::usart::BufferedInterruptHandler<embassy_stm32::peripherals::USART1>;
    USART6 => embassy_stm32::usart::BufferedInterruptHandler<embassy_stm32::peripherals::USART6>;
});

#[cfg(feature = "mb3")]
use contacts::Line;
/// Initialized board peripherals.
#[cfg(feature = "hal")]
pub struct Board {
    /// Dedicated supervisor cadence.
    pub sup_tick: sup_tick::SupTick,
    /// Interrupt-driven host link on USART1 PA9/PA10.
    pub link_uart: embassy_stm32::usart::BufferedUart<'static>,
    /// Particle sensor UART: PA12 RX and PA11 TX.
    /// TX carries the identity requests to a header-0x43 sensor (`purifier/src/mb3/pm.rs`).
    pub pm_uart: embassy_stm32::usart::BufferedUart<'static>,
    /// I2C1 on PB6/PB7: AF4 open-drain with pull-ups, 100 kHz.
    /// The bus also carries the settings EEPROM at 0x50 and the filter tag reader.
    /// Blocking mode avoids DMA, which the pinned simulator does not model. Transfers use no
    /// interrupt; `init` masks the two I2C1 lines again after the HAL enabled them.
    pub th_i2c: i2c::Bus,
    /// I2C3 for the touch controller: SCL PA8, SDA PC9, AF4 with pull-ups, 100 kHz, blocking
    /// with a bus timeout (an absent controller ends each transfer in an error, never a hang).
    pub touch_i2c: i2c::Bus,
    /// Touch controller interrupt on PC7, rising edge, no internal pull.
    pub touch_irq: TouchInput,
    /// Lines held at their stock start-up level.
    pub idle: IdleLines,
    /// OLED panel.
    pub oled: OledBus,
    /// Fan clock on PA1.
    pub fan_clock: fan_clock::FanClock,
    /// TIM8 channel 3 buzzer.
    pub buzzer: buzzer::Buzzer,
    /// Door input on PB4, high means open.
    pub door: DoorInput,
    /// Polled button input on PC12, with no internal pull.
    pub button: embassy_stm32::gpio::Input<'static>,
    /// The three air-quality LEDs (PA6, PA7, PB0).
    pub aqi_leds: aqi_led::AqiLeds,
}
/// Bring up the stock clock tree ([`clocks`]) and the board peripherals.
#[cfg(feature = "hal")]
pub fn init() -> Board {
    use embassy_stm32::gpio::{Level, Output, Speed};
    let mut p = embassy_stm32::init(clocks::config());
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
    let th_pins = (i2c::pin(&mut p.PB6), i2c::pin(&mut p.PB7));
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
    let touch_pins = (i2c::pin(&mut p.PA8), i2c::pin(&mut p.PC9));
    let touch_i2c = embassy_stm32::i2c::I2c::new_blocking(p.I2C3, p.PA8, p.PC9, touch_config);
    // As for I2C1: blocking transfers use no interrupt, so keep the lines off.
    cortex_m::peripheral::NVIC::mask(embassy_stm32::interrupt::I2C3_EV);
    cortex_m::peripheral::NVIC::mask(embassy_stm32::interrupt::I2C3_ER);
    use embassy_stm32::pac;
    let th_i2c = i2c::new(th_i2c, pac::I2C1, th_pins.0, th_pins.1, TH_BUS_TIMEOUT_MS);
    let touch_i2c = i2c::new(
        touch_i2c,
        pac::I2C3,
        touch_pins.0,
        touch_pins.1,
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
        panel: Oled {
            spi: embassy_stm32::spi::Spi::new_txonly(
                p.SPI2,
                p.PB13,
                p.PB15,
                p.DMA1_CH4,
                Irqs,
                oled_config,
            ),
            cs: Output::new(p.PB12, Level::High, Speed::Low),
            dc: Output::new(p.PB14, Level::High, Speed::Low),
        },
        reset: Output::new(p.PC6, Level::Low, Speed::Low),
    };
    Board {
        idle,
        oled,
        th_i2c,
        touch_i2c,
        touch_irq: TouchInput(Line::new_blocking(
            p.PC7,
            p.EXTI7,
            embassy_stm32::gpio::Pull::None,
            embassy_stm32::exti::TriggerEdge::Rising,
        )),
        buzzer: buzzer::Buzzer::new(p.TIM8, p.PC8),
        aqi_leds: aqi_led::AqiLeds::new((p.TIM3, p.TIM13, p.TIM14), (p.PA6, p.PA7, p.PB0)),
        button: embassy_stm32::gpio::Input::new(p.PC12, embassy_stm32::gpio::Pull::None),
        pm_uart,
        sup_tick: sup_tick::SupTick::new(p.TIM4),
        link_uart,
        fan_clock: fan_clock::FanClock::new(p.TIM5, p.PA1),
        door: DoorInput {
            door: Line::new_blocking(
                p.PB4,
                p.EXTI4,
                embassy_stm32::gpio::Pull::None,
                embassy_stm32::exti::TriggerEdge::Rising,
            ),
            _tach: Line::new_blocking(
                p.PA0,
                p.EXTI0,
                embassy_stm32::gpio::Pull::None,
                embassy_stm32::exti::TriggerEdge::Rising,
            ),
        },
    }
}
#[cfg(test)]
mod tests;
