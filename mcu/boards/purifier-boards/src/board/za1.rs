//! Smartmi (za1) wiring. Shared initialization follows in `ports/init.rs`.
use super::{
    Level::High,
    idle::{af, latch},
    pinout::pinout,
};
use embassy_stm32::{exti::TriggerEdge, gpio::Pull};

pub(crate) const CONTACT_PULL: Pull = Pull::None;
pub(crate) const KEY_PULL: Pull = Pull::None;
pub(crate) const KEY_EDGE: TriggerEdge = TriggerEdge::Rising;
pub(crate) const STORAGE_HZ: u32 = 100_000;

pinout! {
    reserve(p) [
        af(p.PA6),
        af(p.PA7),
        af(p.PB0),
        af(p.PB1),
        af(p.PC8), // TIM3, TIM8
        latch(p.PC2, High),
        latch(p.PC12, High),
    ],
    profile: ZA1,
    fan_timer: TIM2,
    miio: USART2,
    i2c { storage: I2C1, climate: I2C2 }
    sensor: PA15,
    fan_pwm: PA1,
    deadline: TIM4,
    tach: PA0,
    tach_irq: EXTI0,
    contact: PB4,
    contact_irq: EXTI4,
    key: PC7,
    key_irq: EXTI7,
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
