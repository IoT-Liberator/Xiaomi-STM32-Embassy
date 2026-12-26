//! Xiaomi 4 Pro (vb4) wiring. Shared initialization follows in `ports/init.rs`.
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
        af(p.PC12),
        idle::rx(p.PD2), // UART5
        af(p.PA9),
        af(p.PA10),
        af(p.PA11),
        af(p.PC9), // TIM1, TIM8
        latch(p.PA15, High),
        latch(p.PC8, High),
        latch(p.PB4, High),
        latch(p.PC13, Low),
    ],
    profile: VB4,
    fan_timer: TIM4,
    miio: UART4,
    i2c { storage: I2C2 }
    sensor: PA1,
    rail: PB5,
    buzzer: PB14,
    fan_pwm: PB8,
    deadline: TIM3,
    tach: PB9,
    tach_irq: EXTI9,
    contact: PC4,
    contact_irq: EXTI4,
    lid: PA5,
    lid_irq: EXTI5,
    key: PB7,
    key_irq: EXTI7,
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
