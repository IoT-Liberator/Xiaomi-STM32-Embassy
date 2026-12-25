//! IRQs owned by this application. Blocking EXTI pins keep their IMR bits set.
use crate::inputs::{Events, Lines};
use embassy_stm32::{interrupt, pac, peripherals, usart};

fn lines() -> Lines {
    match super::identify::kind() {
        super::Kind::Mb3 => crate::inputs::MB3,
        super::Kind::Meb1 => crate::inputs::MEB1,
        super::Kind::Mb5 | super::Kind::Mb5a => crate::inputs::MB5,
        super::Kind::Vb4 => crate::inputs::VB4,
        super::Kind::Za1 => crate::inputs::ZA1,
    }
}

pub(super) static EVENTS: Events = Events::new();

embassy_stm32::bind_interrupts!(pub(super) struct UartIrqs {
    USART1 => usart::BufferedInterruptHandler<peripherals::USART1>;
    USART2 => usart::BufferedInterruptHandler<peripherals::USART2>;
    #[cfg(feature = "f412")]
    USART6 => usart::BufferedInterruptHandler<peripherals::USART6>;
    #[cfg(feature = "f412")]
    USART3 => usart::BufferedInterruptHandler<peripherals::USART3>;
    #[cfg(not(feature = "f412"))]
    UART4 => usart::BufferedInterruptHandler<peripherals::UART4>;
});

// USART1 uses its RX interrupt for gestures. It never claims this channel.
#[cfg(not(feature = "f412"))]
embassy_stm32::bind_interrupts!(pub(super) struct DisplayIrq {
    DMA1_CHANNEL5 => embassy_stm32::dma::InterruptHandler<peripherals::DMA1_CH5>;
});

fn handle(group: u32) {
    let lines = lines();
    let owned = lines.fg | lines.door | lines.lid | lines.key;
    let pending = pac::EXTI.pr(0).read().0 & owned & group;
    // W1C: never include a bit that wasn't in this vector's snapshot.
    pac::EXTI.pr(0).write(|w| w.0 = pending);
    if pending & (lines.door | lines.lid) != 0 {
        super::emergency_stop();
    }
    EVENTS.record(lines, pending);
}

#[interrupt]
fn EXTI0() {
    handle(1);
}
#[interrupt]
fn EXTI2() {
    handle(1 << 2);
}
#[interrupt]
fn EXTI4() {
    handle(1 << 4);
}
#[interrupt]
fn EXTI9_5() {
    handle(0x03e0);
}
#[interrupt]
fn EXTI15_10() {
    handle(0xfc00);
}
