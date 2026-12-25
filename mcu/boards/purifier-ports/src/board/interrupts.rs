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

/// Handlers under the names of the vector table, or, with two families in one program,
/// functions for a table of this family's own.
#[cfg(not(feature = "uni"))]
macro_rules! handlers {
    ($($(#[$m:meta])* $name:ident => $run:expr;)*) => {
        $($(#[$m])* #[embassy_stm32::interrupt] fn $name() { $run })*
    };
}
#[cfg(feature = "uni")]
macro_rules! handlers {
    ($($(#[$m:meta])* $name:ident => $run:expr;)*) => {
        $($(#[$m])* #[allow(non_snake_case)] pub(crate) extern "C" fn $name() { $run })*
    };
}
pub(super) use handlers;

#[cfg(not(feature = "uni"))]
macro_rules! bind {
    ($($t:tt)*) => { embassy_stm32::bind_interrupts!($($t)*); };
}
#[cfg(feature = "uni")]
macro_rules! bind {
    ($v:vis struct $s:ident { $($(#[$m:meta])* $irq:ident => $h:ty;)* }) => {
        #[derive(Clone, Copy)]
        $v struct $s;
        $(
            $(#[$m])*
            #[allow(non_snake_case)]
            pub(crate) extern "C" fn $irq() {
                // SAFETY: called from the vector of this line only.
                unsafe { <$h as interrupt::typelevel::Handler<interrupt::typelevel::$irq>>::on_interrupt() }
            }
            $(#[$m])*
            // SAFETY: the table calls the function above.
            unsafe impl interrupt::typelevel::Binding<interrupt::typelevel::$irq, $h> for $s {}
        )*
    };
}

bind!(pub(super) struct UartIrqs {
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
bind!(pub(super) struct DisplayIrq {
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

handlers! {
    EXTI0 => handle(1);
    EXTI2 => handle(1 << 2);
    EXTI4 => handle(1 << 4);
    EXTI9_5 => handle(0x03e0);
    EXTI15_10 => handle(0xfc00);
}

/// Every handler with its line.
#[cfg(feature = "uni")]
pub const HANDLERS: &[(usize, extern "C" fn())] = &{
    use embassy_stm32::interrupt as i;
    [
        (i::EXTI0 as usize, EXTI0 as extern "C" fn()),
        (i::EXTI2 as usize, EXTI2),
        (i::EXTI4 as usize, EXTI4),
        (i::EXTI9_5 as usize, EXTI9_5),
        (i::EXTI15_10 as usize, EXTI15_10),
        (i::USART1 as usize, USART1),
        (i::USART2 as usize, USART2),
        (i::TIM4 as usize, super::deadline::TIM4),
        #[cfg(feature = "f412")]
        (i::USART6 as usize, USART6),
        #[cfg(feature = "f412")]
        (i::USART3 as usize, USART3),
        #[cfg(feature = "f412")]
        (
            i::TIM8_TRG_COM_TIM14 as usize,
            super::buzzer::TIM8_TRG_COM_TIM14,
        ),
        #[cfg(feature = "f412")]
        (i::TIM8_UP_TIM13 as usize, super::buzzer::TIM8_UP_TIM13),
        #[cfg(not(feature = "f412"))]
        (i::UART4 as usize, UART4),
        #[cfg(not(feature = "f412"))]
        (i::DMA1_CHANNEL5 as usize, DMA1_CHANNEL5),
        #[cfg(not(feature = "f412"))]
        (i::TIM3 as usize, super::deadline::TIM3),
        #[cfg(not(feature = "f412"))]
        (i::TIM8_UP as usize, super::buzzer::TIM8_UP),
    ]
};
