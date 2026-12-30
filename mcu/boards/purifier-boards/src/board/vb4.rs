//! Xiaomi 4 Pro (vb4) wiring. Shared initialization follows in `purifier-boards/src/init.rs`.
//! The buzzer supply is separate from the tone in `drivers/buzzer/sequence.rs`.
//! See `drivers/air_treatment.rs` for the ionizer and `drivers/contacts/interrupts.rs`
//! for shutdown on either lid or door opening.
use super::{
    Level::High,
    idle::{self, af, latch},
    pinout::pinout,
};
use embassy_stm32::{exti::TriggerEdge, gpio::Pull};

pub(crate) const RAIL_START: super::Level = High;
pub(crate) const SENSOR_START: super::Level = super::Level::Low;
pub(crate) const RFID_RESET_START: super::Level = super::Level::Low;
pub(crate) const CONTACT_PULL: Pull = Pull::Up;
pub(crate) const KEY_PULL: Pull = Pull::Up;
pub(crate) const KEY_EDGE: TriggerEdge = TriggerEdge::Falling;
pub(crate) const STORAGE_HZ: u32 = 100_000;

pub(crate) use super::idle::PC13 as IONIZER;

pub use crate::resources::keys::Scanned as KeyInputs;
pub(crate) const KEY_LINE: crate::KeyLine = crate::KeyLine::ActiveLow;
pub(crate) const HOST_BUFFER: usize = 512;
pub(crate) const FAN_START_HZ: u32 = 225;
pub(crate) const FAN_SLEW: embassy_stm32::gpio::Speed = embassy_stm32::gpio::Speed::Low;
pub(crate) const SPI_SLEW: embassy_stm32::gpio::Speed = embassy_stm32::gpio::Speed::Low;
pub(crate) const I2C_SLEW: embassy_stm32::gpio::Speed = embassy_stm32::gpio::Speed::Low;
pub(crate) type Reserved = [embassy_stm32::gpio::Flex<'static>; 10];

pinout! {
    profile: VB4,
    fan: TIM4, PB8, 3, ITR2,
    buzzer: TIM8, PC9, 4,
    reserve(p, tone_pin) [
        af(p.PC12),
        idle::rx(p.PD2), // UART5
        af(p.PA9),
        af(p.PA10),
        af(p.PA11),
        af(tone_pin),
        latch(p.PA15, High),
        latch(p.PC8, High),
        latch(p.PB4, High),
        IONIZER.claim(p.PC13),
    ],
    edges { tach: EXTI9, contact: EXTI4, key: EXTI7, lid: EXTI5 }
    miio: UART4,
    i2c { storage: I2C2 }
    sensor: PA1,
    rail: PB5,
    buzzer_enable: PB14, // Supply enable, independent of the tone.
    deadline: TIM3,
    tach: PB9,
    contact: PC4,
    lid: PA5,
    key: PB7,
    key2: PB6,
    key3: PB0,

    storage_scl: PB10,
    storage_sda: PB11,
    oled_spi: SPI2,
    oled_cs: PB12,
    oled_sck: PB13,
    oled_mosi: PB15,
    oled_dc: PC6,
    oled_rst: PC7,
    rfid_rst: PB2,
    oled_dma: DMA1_CH5,
    miio_rx: PC11,
    miio_tx: PC10,
    pm: USART2,
    pm_rx: PA3,
    pm_tx: PA2,
}
