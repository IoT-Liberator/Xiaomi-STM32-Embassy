//! Smartmi (za1) wiring. Shared initialization follows in `purifier-boards/src/init.rs`.
//! The notes in `drivers/buzzer/sequence.rs` use the timer below.
//! The second sensor bus is configured in `drivers/i2c.rs`.
use super::{
    Level::High,
    idle::{af, latch},
    pinout::pinout,
};
use embassy_stm32::{exti::TriggerEdge, gpio::Pull};

pub(crate) const SENSOR_START: super::Level = super::Level::Low;
pub(crate) const RFID_RESET_START: super::Level = super::Level::Low;
pub(crate) const CONTACT_PULL: Pull = Pull::None;
pub(crate) const KEY_PULL: Pull = Pull::None;
pub(crate) const KEY_EDGE: TriggerEdge = TriggerEdge::Rising;
pub(crate) const STORAGE_HZ: u32 = 100_000;

pub use crate::resources::keys::Scanned as KeyInputs;
pub(crate) const KEY_LINE: crate::KeyLine = crate::KeyLine::ActiveHigh;
pub(crate) const HOST_BUFFER: usize = 512;
pub(crate) const FAN_START_HZ: u32 = 225;
pub(crate) const FAN_SLEW: embassy_stm32::gpio::Speed = embassy_stm32::gpio::Speed::Low;
pub(crate) const SPI_SLEW: embassy_stm32::gpio::Speed = embassy_stm32::gpio::Speed::Low;
pub(crate) const I2C_SLEW: embassy_stm32::gpio::Speed = embassy_stm32::gpio::Speed::Low;
pub(crate) type Reserved = [embassy_stm32::gpio::Flex<'static>; 7];

pinout! {
    profile: ZA1,
    fan: TIM2, PA1, 2, ITR3,
    buzzer: TIM8, PC8, 3,
    reserve(p, tone_pin) [
        af(p.PA6),
        af(p.PA7),
        af(p.PB0),
        af(p.PB1),
        af(tone_pin),
        latch(p.PC2, High),
        latch(p.PC12, High),
    ],
    edges { tach: EXTI0, contact: EXTI4, key: EXTI7 }
    miio: USART2,
    i2c { storage: I2C1, climate: I2C2 }
    sensor: PA15,
    deadline: TIM4,
    tach: PA0,
    contact: PB4,
    key: PC7,
    key2: PC15,

    storage_scl: PB6,
    storage_sda: PB7,
    climate_scl: PB10,
    climate_sda: PB11,
    oled_spi: SPI2,
    oled_cs: PB12,
    oled_sck: PB13,
    oled_mosi: PB15,
    oled_dc: PB14,
    oled_rst: PC6,
    rfid_rst: PB8,
    oled_dma: DMA1_CH5,
    miio_rx: PA3,
    miio_tx: PA2,
    pm: UART4,
    pm_rx: PC11,
    pm_tx: PC10,
    gestures: USART1,
    gestures_rx: PA10,
    gestures_tx: PA9,
}
