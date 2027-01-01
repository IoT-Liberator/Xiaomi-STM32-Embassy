//! Routes used by the board adapters. The HAL remains the authority for its
//! typed alternate-function bindings and configures RCC. The portable table
//! covers the timer outputs programmed directly and the fixed DMA/IRQ routes
//! needed for host inspection and for the adapter without an Embassy HAL.
use super::{DmaChannel, DmaRoute, GateRoute, Irq, PeripheralMap, TimerChannel};
use bus_config::Oscillator;

impl PeripheralMap {
    /// OSC_IN and OSC_OUT from the selected metapac RCC pin map. The internal
    /// clock and the low-speed RC source for RTC require no external pads.
    pub const fn crystal_pads(self, oscillator: Oscillator) -> Option<[&'static str; 2]> {
        match oscillator {
            Oscillator::Internal => None,
            Oscillator::Crystal(_) => Some(match self {
                Self::Stm32f412re => ["PH0", "PH1"],
                Self::Stm32f103rc | Self::Stm32f103re => ["PD0", "PD1"],
                Self::Stm32f030c8 => ["PF0", "PF1"],
            }),
        }
    }
}

pub(super) const fn has_gpio(hal: PeripheralMap, port: u8, pin: u8) -> bool {
    if pin >= 16 {
        return false;
    }
    // Package GPIOs follow the selected STM32 metapac pin list. Availability
    // also depends on the active clock source and the board's reservations.
    match hal {
        PeripheralMap::Stm32f030c8 => {
            port < 2 || (port == 2 && pin >= 13) || (port == 5 && matches!(pin, 0 | 1 | 6 | 7))
        }
        PeripheralMap::Stm32f412re => port < 3 || (port == 3 && pin == 2) || (port == 7 && pin < 2),
        PeripheralMap::Stm32f103rc | PeripheralMap::Stm32f103re => {
            port < 3 || (port == 3 && pin <= 2)
        }
    }
}

pub(super) const fn has_timer(hal: PeripheralMap, timer: u8) -> bool {
    match hal {
        PeripheralMap::Stm32f030c8 => matches!(timer, 1 | 3 | 6 | 14..=17),
        PeripheralMap::Stm32f412re => matches!(timer, 1..=14),
        PeripheralMap::Stm32f103rc | PeripheralMap::Stm32f103re => matches!(timer, 1..=8),
    }
}

pub(super) const fn output_af(
    hal: PeripheralMap,
    port: u8,
    pin: u8,
    output: TimerChannel,
) -> Option<u8> {
    let signal = (port, pin, output.timer, output.channel);
    match hal {
        PeripheralMap::Stm32f412re => match signal {
            (0, 9, 1, 2) | (0, 15, 2, 1) | (1, 10, 2, 3) => Some(1),
            (0, 6, 3, 1) | (0, 7, 3, 2) | (1, 0, 3, 3) | (1, 5, 3, 2) | (0, 1, 5, 2) => Some(2),
            (2, 7, 8, 2) | (2, 8, 8, 3) => Some(3),
            (0, 6, 13, 1) | (0, 7, 14, 1) => Some(9),
            _ => None,
        },
        PeripheralMap::Stm32f103rc | PeripheralMap::Stm32f103re => match signal {
            (0, 9, 1, 2)
            | (0, 10, 1, 3)
            | (0, 11, 1, 4)
            | (0, 1, 2, 2)
            | (0, 6, 3, 1)
            | (0, 7, 3, 2)
            | (1, 0, 3, 3)
            | (1, 1, 3, 4)
            | (1, 8, 4, 3)
            | (2, 8, 8, 3)
            | (2, 9, 8, 4) => Some(0),
            _ => None,
        },
        PeripheralMap::Stm32f030c8 => match signal {
            (1, 0, 3, 3) | (1, 1, 3, 4) => Some(1),
            (0, 4 | 7, 14, 1) => Some(4),
            (1, 8, 16, 1) | (1, 9, 17, 1) => Some(2),
            _ => None,
        },
    }
}

// Existing TRGO/ITR combinations used by the independent cutoff circuit.
// The update vectors follow the F412 and F103-compatible interrupt tables.
pub(super) const fn gate(hal: PeripheralMap, drive: u8, deadline: u8) -> Option<GateRoute> {
    let trigger = match (hal, drive, deadline) {
        (PeripheralMap::Stm32f412re, 5, 4)
        | (PeripheralMap::Stm32f103rc | PeripheralMap::Stm32f103re, 4, 3) => 2,
        (PeripheralMap::Stm32f412re, 3, 4)
        | (PeripheralMap::Stm32f103rc | PeripheralMap::Stm32f103re, 2, 4) => 3,
        _ => return None,
    };
    match timer_irq(hal, deadline) {
        Some(deadline_irq) => Some(GateRoute {
            trigger,
            deadline_irq,
        }),
        None => None,
    }
}

pub(super) const fn exti_irq(hal: PeripheralMap, line: u8) -> Irq {
    Irq(match hal {
        PeripheralMap::Stm32f030c8 => match line {
            0..=1 => 5,
            2..=3 => 6,
            _ => 7,
        },
        _ => match line {
            0..=4 => 6 + line,
            5..=9 => 23,
            _ => 40,
        },
    })
}

// These are the supported SPI2 transmit routes for the current drivers.
// A free choice selects among implemented routes. A conflicting claim cannot
// silently move the transfer to a different stream or change its IRQ.
pub(super) const fn spi_tx_dma(hal: PeripheralMap, instance: u8) -> Option<DmaRoute> {
    let (channel, request, irq) = match (hal, instance) {
        (PeripheralMap::Stm32f412re, 2) => (4, Some(0), 15),
        (PeripheralMap::Stm32f103rc | PeripheralMap::Stm32f103re, 2) => (5, None, 15),
        _ => return None,
    };
    Some(DmaRoute {
        channel: DmaChannel {
            controller: 1,
            channel,
        },
        request,
        irq: Irq(irq),
    })
}

pub(super) const fn uart_rx_dma(hal: PeripheralMap, instance: u8) -> Option<DmaRoute> {
    let (channel, irq) = match (hal, instance) {
        (PeripheralMap::Stm32f030c8, 1) => (3, 10),
        (PeripheralMap::Stm32f030c8, 2) => (5, 11),
        _ => return None,
    };
    Some(DmaRoute {
        channel: DmaChannel {
            controller: 1,
            channel,
        },
        request: None,
        irq: Irq(irq),
    })
}

/// Update vectors for the timer instances used by the firmware adapters.
/// Compare channels of TIM2 through TIM5 use the same vector as update.
pub const fn timer_irq(hal: PeripheralMap, timer: u8) -> Option<Irq> {
    Some(Irq(match (hal, timer) {
        (PeripheralMap::Stm32f030c8, 3) => 16,
        (PeripheralMap::Stm32f030c8, 6) => 17,
        (PeripheralMap::Stm32f030c8, 14) => 19,
        (PeripheralMap::Stm32f412re, 14) => 45, // TIM8_TRG_COM_TIM14
        (
            PeripheralMap::Stm32f412re | PeripheralMap::Stm32f103rc | PeripheralMap::Stm32f103re,
            8,
        ) => 44,
        (
            PeripheralMap::Stm32f412re | PeripheralMap::Stm32f103rc | PeripheralMap::Stm32f103re,
            2..=4,
        ) => 26 + timer,
        (
            PeripheralMap::Stm32f412re | PeripheralMap::Stm32f103rc | PeripheralMap::Stm32f103re,
            5,
        ) => 50,
        _ => return None,
    }))
}

/// Maskable USART/UART vectors on the available processor maps.
pub const fn uart_irq(hal: PeripheralMap, instance: u8) -> Option<Irq> {
    Some(Irq(match (hal, instance) {
        (PeripheralMap::Stm32f030c8, 1) => 27,
        (PeripheralMap::Stm32f030c8, 2) => 28,
        (PeripheralMap::Stm32f412re, 6) => 71,
        (PeripheralMap::Stm32f103rc | PeripheralMap::Stm32f103re, 4) => 52,
        (PeripheralMap::Stm32f103rc | PeripheralMap::Stm32f103re, 5) => 53,
        (
            PeripheralMap::Stm32f412re | PeripheralMap::Stm32f103rc | PeripheralMap::Stm32f103re,
            1..=3,
        ) => 36 + instance,
        _ => return None,
    }))
}

/// Available hardware vectors for the current software interrupt executor.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SoftwareVector {
    /// SDIO interrupt vector.
    Sdio,
    /// SPI3 interrupt vector.
    Spi3,
    /// SPI4 interrupt vector.
    Spi4,
}

impl SoftwareVector {
    /// Resolve the vector on the processor implementing the executor.
    pub const fn irq(self, hal: PeripheralMap) -> Option<Irq> {
        match (hal, self) {
            (PeripheralMap::Stm32f030c8, _) => None,
            (_, Self::Sdio) => Some(Irq(49)),
            (_, Self::Spi3) => Some(Irq(51)),
            (PeripheralMap::Stm32f412re, Self::Spi4) => Some(Irq(84)),
            _ => None,
        }
    }
}
