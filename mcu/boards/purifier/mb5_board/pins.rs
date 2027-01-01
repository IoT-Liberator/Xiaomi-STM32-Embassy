//! Xiaomi 4 (mb5) wiring. Shared initialization follows in `purifier-boards/src/init.rs`.
//! See `drivers/buzzer/sequence.rs` for notes and `drivers/air_treatment.rs`
//! for the ionizer. Lid and door both stop the drive in `drivers/contacts/interrupts.rs`.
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

pub(crate) use super::idle::PC13 as IONIZER;

pub use crate::resources::keys::Scanned as KeyInputs;
pub(crate) const KEY_LINE: crate::KeyLine = crate::KeyLine::ActiveLow;
pub(crate) const HOST_BUFFER: usize = 512;
pub(crate) const FAN_START_HZ: u32 = 225;
pub(crate) const FAN_SLEW: embassy_stm32::gpio::Speed = embassy_stm32::gpio::Speed::Low;
pub(crate) const I2C_SLEW: embassy_stm32::gpio::Speed = embassy_stm32::gpio::Speed::Low;
pub(crate) type Reserved = [embassy_stm32::gpio::Flex<'static>; 10];

pinout! {
    fan: TIM2, PA1, 2, ITR3,
    buzzer: TIM8, PC8, 3,
    reserve(p, tone_pin) [
        af(p.PA2),
        idle::rx(p.PA3), // USART2
        af(p.PA6),
        af(p.PA7),
        af(p.PB0),
        af(tone_pin),
        latch(p.PA5, High),
        latch(p.PA11, High),
        latch(p.PC7, High),
        IONIZER.claim(p.PC13),
    ],
    edges { tach: EXTI0, contact: EXTI4, key: EXTI10, lid: EXTI2 }
    miio: USART1, particles: UART4,
    display: SPI2, DMA1_CH5, DMA1_CHANNEL5,
    deadline: TIM4, timebase: TIM5,
    motor_executor: SPI3, motor_tick: SDIO,
    i2c { storage: I2C1 }
    sensor: PA15,
    rail: PC3,
    tach: PA0,
    contact: PB4,
    lid: PD2,
    key: PB10,
    key2: PB11,
    key3: PC12,

    storage_scl: PB6,
    storage_sda: PB7,
    oled_cs: PB12,
    oled_sck: PB13,
    oled_mosi: PB15,
    oled_dc: PB14,
    oled_rst: PC6,
    rfid_rst: PB8,
    miio_rx: PA10,
    miio_tx: PA9,
    pm_rx: PC11,
    pm_tx: PC10,
}
