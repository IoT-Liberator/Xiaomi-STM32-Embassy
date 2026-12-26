//! Calibration, sensor and input policy for the 3H task interfaces.
//! Pin assignments are in board/mb3.rs. Speed tables come from purifier-profiles.
/// OLED SPI clock, as stock.
pub const OLED_SPI_HZ: u32 = crate::timing::MB3.apb1 / crate::timing::MB3.spi_div;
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
pub const TOUCH_BUS_TIMEOUT_MS: u32 = crate::drivers::BUS_TIMEOUT_MS;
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
pub const TH_BUS_TIMEOUT_MS: u32 = crate::drivers::BUS_TIMEOUT_MS;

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

/// The 3H starts off without a recognised image and also powers off at factory reset.
#[must_use]
pub const fn boot_settings() -> purifier_core::Settings {
    purifier_core::Settings::FACTORY
}
