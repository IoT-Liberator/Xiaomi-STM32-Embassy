//! Xiaomi Elite (meb1) wiring. Shared initialization follows in `ports/init.rs`.
use super::{
    Level::{High, Low},
    idle::{af, latch},
    pinout::pinout,
};
use embassy_stm32::{exti::TriggerEdge, gpio::Pull};

pub(crate) const RAIL_START: super::Level = Low;
pub(crate) const CONTACT_PULL: Pull = Pull::Up;
pub(crate) const KEY_PULL: Pull = Pull::None;
pub(crate) const KEY_EDGE: TriggerEdge = TriggerEdge::Falling;
pub(crate) const STORAGE_HZ: u32 = 400_000;

pinout! {
    reserve(p) [
        af(p.PA11, 8),
        af(p.PA12, 8), // USART6
        af(p.PA7, 9),  // TIM14 tone
        af(p.PA9, 1),
        af(p.PA15, 1),
        af(p.PB10, 1),
        af(p.PC7, 3),
        af(p.PC8, 3),
        latch(p.PA1, Low),
        latch(p.PB1, High),
        latch(p.PC10, High),
        latch(p.PC13, High),
        latch(p.PC14, High),
        latch(p.PB3, Low),  // UV
        latch(p.PC11, Low), // Plasma
    ],
    profile: MEB1,
    fan_timer: TIM3,
    miio: USART1,
    i2c { storage: I2C1, climate: I2C3 }
    sensor: PA0,
    rail: PD2,
    release: PC0,
    fan_pwm: PB5,
    deadline: TIM4,
    tach: PB4,
    tach_irq: EXTI4,
    contact: PA5,
    contact_irq: EXTI5,
    key: PA10,
    key_irq: EXTI10,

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
