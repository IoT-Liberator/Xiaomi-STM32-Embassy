//! Xiaomi Elite (meb1) wiring. Shared initialization follows in `purifier-boards/src/init.rs`.
//! PA0 enables the particle sensor. Its use as a recovery pulse is unqualified.
//! See particle_recovery_ms in ../lib.rs for the recovery policy.
//! See `drivers/buzzer/sequence.rs` for the separate chime strike and
//! `drivers/air_treatment.rs` for the plasma and UV outputs.
use super::{
    Level::{High, Low},
    idle::{af, latch},
    pinout::pinout,
};
use embassy_stm32::{exti::TriggerEdge, gpio::Pull};

pub(crate) const RAIL_START: super::Level = Low;
pub(crate) const SENSOR_START: super::Level = super::Level::Low;
pub(crate) const RFID_RESET_START: super::Level = super::Level::Low;
pub(crate) const CONTACT_PULL: Pull = Pull::Up;
pub(crate) const KEY_PULL: Pull = Pull::None;
pub(crate) const KEY_EDGE: TriggerEdge = TriggerEdge::Falling;
pub(crate) const STORAGE_HZ: u32 = 400_000;

pub(crate) use super::idle::{PA1 as CHIME_STRIKE, PB3 as UV, PC11 as PLASMA};

pub use crate::resources::keys::Scanned as KeyInputs;
pub(crate) const KEY_LINE: crate::KeyLine = crate::KeyLine::SharedInterrupt;
pub(crate) const HOST_BUFFER: usize = 512;
pub(crate) const FAN_START_HZ: u32 = 225;
pub(crate) const FAN_SLEW: embassy_stm32::gpio::Speed = embassy_stm32::gpio::Speed::Low;
pub(crate) const SPI_SLEW: embassy_stm32::gpio::Speed = embassy_stm32::gpio::Speed::Low;
pub(crate) const I2C_SLEW: embassy_stm32::gpio::Speed = embassy_stm32::gpio::Speed::Low;
pub(crate) type Reserved = [embassy_stm32::gpio::Flex<'static>; 15];

pinout! {
    profile: MEB1,
    fan: TIM3, PB5, 2, ITR3,
    buzzer: TIM14, PA7, 1,
    reserve(p, tone_pin) [
        af(p.PA11, 8),
        af(p.PA12, 8), // USART6
        af(tone_pin, 9),
        af(p.PA9, 1),
        af(p.PA15, 1),
        af(p.PB10, 1),
        af(p.PC7, 3),
        af(p.PC8, 3),
        CHIME_STRIKE.claim(p.PA1),
        latch(p.PB1, High),
        latch(p.PC10, High),
        latch(p.PC13, High),
        latch(p.PC14, High),
        UV.claim(p.PB3),
        PLASMA.claim(p.PC11),
    ],
    edges { tach: EXTI4, contact: EXTI5, key: EXTI10 }
    miio: USART1,
    i2c { storage: I2C1, climate: I2C3 }
    sensor: PA0,
    rail: PD2,
    release: PC0,
    deadline: TIM4,
    tach: PB4,
    contact: PA5,
    key: PA10,

    storage_scl: PB8,
    storage_sda: PB9,
    climate_scl: PA8,
    climate_sda: PC9,
    oled_spi: SPI2,
    oled_cs: PB12,
    oled_sck: PB13,
    oled_mosi: PB15,
    oled_dc: PC6,
    oled_rst: PB14,
    rfid_rst: PC12,
    oled_dma: DMA1_CH4,
    miio_rx: PB7,
    miio_tx: PB6,
    pm: USART2,
    pm_rx: PA3,
    pm_tx: PA2,
}
