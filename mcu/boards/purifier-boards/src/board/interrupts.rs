//! IRQs owned by this application. Blocking EXTI pins keep their IMR bits set.
use crate::inputs::Events;
#[cfg(feature = "mb5")]
use crate::inputs::MB5 as LINES;
#[cfg(feature = "meb1")]
use crate::inputs::MEB1 as LINES;
#[cfg(feature = "vb4")]
use crate::inputs::VB4 as LINES;
#[cfg(feature = "za1")]
use crate::inputs::ZA1 as LINES;
use embassy_stm32::{interrupt, pac, peripherals, usart};

pub(super) static EVENTS: Events = Events::new();

embassy_stm32::bind_interrupts!(pub(super) struct UartIrqs {
    #[cfg(not(feature = "vb4"))]
    USART1 => usart::BufferedInterruptHandler<peripherals::USART1>;
    #[cfg(not(feature = "mb5"))]
    USART2 => usart::BufferedInterruptHandler<peripherals::USART2>;
    #[cfg(not(feature = "meb1"))]
    UART4 => usart::BufferedInterruptHandler<peripherals::UART4>;
});

// USART1 uses interrupt buffering. It never claims the SPI2 DMA channel.
embassy_stm32::bind_interrupts!(pub(super) struct DisplayIrq {
    #[cfg(feature = "meb1")]
    DMA1_STREAM4 => embassy_stm32::dma::InterruptHandler<peripherals::DMA1_CH4>;
    #[cfg(not(feature = "meb1"))]
    DMA1_CHANNEL5 => embassy_stm32::dma::InterruptHandler<peripherals::DMA1_CH5>;
});

fn handle(group: u32) {
    let owned = LINES.fg | LINES.door | LINES.lid | LINES.key;
    let pending = pac::EXTI.pr(0).read().0 & owned & group;
    // W1C: never include a bit that wasn't in this vector's snapshot.
    pac::EXTI.pr(0).write(|w| w.0 = pending);
    if pending & (LINES.door | LINES.lid) != 0 {
        super::emergency_stop();
    }
    EVENTS.record(LINES, pending);
}

#[cfg(any(feature = "mb5", feature = "za1"))]
#[interrupt]
fn EXTI0() {
    handle(1);
}
#[cfg(feature = "mb5")]
#[interrupt]
fn EXTI2() {
    handle(1 << 2);
}
#[interrupt]
fn EXTI4() {
    handle(1 << 4);
}
#[cfg(not(feature = "mb5"))]
#[interrupt]
fn EXTI9_5() {
    handle(0x03e0);
}
#[cfg(any(feature = "meb1", feature = "mb5"))]
#[interrupt]
fn EXTI15_10() {
    handle(0xfc00);
}
