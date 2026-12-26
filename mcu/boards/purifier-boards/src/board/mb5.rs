//! Xiaomi 4 (mb5) wiring. Shared initialization follows in `ports/init.rs`.
use super::{
    Level::{High, Low},
    idle::{self, af, latch},
    pinout::pinout,
};
use embassy_stm32::{exti::TriggerEdge, gpio::Pull};

pub(crate) const RAIL_START: super::Level = High;
pub(crate) const CONTACT_PULL: Pull = Pull::Up;
pub(crate) const KEY_PULL: Pull = Pull::Up;
pub(crate) const KEY_EDGE: TriggerEdge = TriggerEdge::Falling;
pub(crate) const STORAGE_HZ: u32 = 100_000;

pinout! {
    reserve(p) [
        af(p.PA2),
        idle::rx(p.PA3), // USART2
        af(p.PA6),
        af(p.PA7),
        af(p.PB0),
        af(p.PC8), // TIM3, TIM8
        latch(p.PA5, High),
        latch(p.PA11, High),
        latch(p.PC7, High),
        latch(p.PC13, Low),
    ],
    profile: MB5,
    fan_timer: TIM2,
    miio: USART1,
    i2c { storage: I2C1 }
    sensor: PA15,
    rail: PC3,
    fan_pwm: PA1,
    deadline: TIM4,
    tach: PA0,
    tach_irq: EXTI0,
    contact: PB4,
    contact_irq: EXTI4,
    lid: PD2,
    lid_irq: EXTI2,
    key: PB10,
    key_irq: EXTI10,
    key2: PB11,
    key3: PC12,

    storage_scl: PB6,
    storage_sda: PB7,
    oled_spi: SPI2,
    oled_cs: PB12,
    oled_sck: PB13,
    oled_mosi: PB15,
    oled_dc: PB14,
    oled_rst: PC6,
    rfid_rst: PB8,
    oled_dma: DMA1_CH5,
    miio_rx: PA10,
    miio_tx: PA9,
    pm: UART4,
    pm_rx: PC11,
    pm_tx: PC10,
}
