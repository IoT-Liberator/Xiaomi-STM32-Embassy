//! Xiaomi 3H (mb3) wiring. Storage shares I2C1 with climate and RFID.
//! The touch controller has its own bus. TIM4 gates TIM5 via ITR2.
//! The buzzer task gates a single tone in `drivers/buzzer/fixed.rs`.
use super::pinout::pinout;
use embassy_stm32::{exti::TriggerEdge, gpio::Pull};
pub(crate) const SENSOR_START: super::Level = super::Level::High;
pub(crate) const RFID_RESET_START: super::Level = super::Level::High;
pub(crate) const CONTACT_PULL: Pull = Pull::None;
pub(crate) const KEY_PULL: Pull = Pull::None;
pub(crate) const KEY_EDGE: TriggerEdge = TriggerEdge::Rising;
pub(crate) const STORAGE_HZ: u32 = 100_000;

pub use crate::resources::keys::DedicatedTouch as KeyInputs;
pub(crate) const KEY_LINE: crate::KeyLine = crate::KeyLine::DedicatedInterrupt;
pub(crate) const HOST_BUFFER: usize = 1024;
pub(crate) const FAN_START_HZ: u32 = 1000;
pub(crate) const FAN_SLEW: embassy_stm32::gpio::Speed = embassy_stm32::gpio::Speed::VeryHigh;
pub(crate) const SPI_SLEW: embassy_stm32::gpio::Speed = embassy_stm32::gpio::Speed::VeryHigh;
pub(crate) const I2C_SLEW: embassy_stm32::gpio::Speed = embassy_stm32::gpio::Speed::Medium;
pub(crate) type Reserved = ();

pinout! {
    profile: MB3,
    fan: TIM5, PA1, 2, ITR2,
    buzzer: TIM8, PC8, 3,
    reserve(p, tone_pin) (),
    edges { tach: EXTI0, contact: EXTI4, key: EXTI7 }
    miio: USART1,
    i2c { storage: I2C1, touch: I2C3 }
    sensor: PA15,
    sensor_aux: PC10,
    idle_high: PB9,
    deadline: TIM4,
    tach: PA0,
    contact: PB4,
    key: PC7,
    rear_button: PC12,
    storage_scl: PB6,
    storage_sda: PB7,
    touch_scl: PA8,
    touch_sda: PC9,
    oled_spi: SPI2,
    oled_cs: PB12,
    oled_sck: PB13,
    oled_mosi: PB15,
    oled_dc: PB14,
    oled_rst: PC6,
    rfid_rst: PB8,
    oled_dma: DMA1_CH4,
    miio_rx: PA10,
    miio_tx: PA9,
    pm: USART6,
    pm_rx: PA12,
    pm_tx: PA11,
    red_timer: TIM3,
    green_timer: TIM13,
    orange_timer: TIM14,
    green: PA6,
    orange: PA7,
    red: PB0,
}
