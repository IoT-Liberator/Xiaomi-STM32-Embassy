//! Build-time allocation of processor resources for a physical assembly.
//!
//! Declare exclusive, validated assignments first, then allocate optional
//! resources. Successful claims persist. A rejected request leaves no claims.
//!
//! The owner identifies a physical component or an assembly of pins. The
//! claim method and returned route describe the electrical function selected
//! for this plan. A board adapter applies the result to its typed HAL handles.
//! Repeating the owner name never grants shared access. To evaluate another
//! set of active connections, resolve it independently with the permanent
//! claims and that set alone.
use crate::{PeripheralMap, Processor};
use bus_config::Clocks;

mod buses;
mod interrupts;
mod routes;
mod timers;

pub use buses::{DmaChannel, DmaRoute};
pub use interrupts::{ExtiRoute, Irq};
pub use routes::{SoftwareVector, timer_irq, uart_irq};
pub use timers::{GateRoute, PwmPeriod, PwmResolution, PwmRoute, TimerChannel, TimerOutput};

use interrupts::IrqClaim;
use timers::TimerClaims;

/// A particular assignment, an optional preference, or the first legal route.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Selection<T> {
    /// Keep the declared assignment or report why it is unavailable.
    On(T),
    /// Try this assignment before other legal routes.
    Prefer(T),
    /// Select the first available route in processor order.
    Any,
}

/// The failing resource, with zero-based GPIO port numbers.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Resource {
    /// GPIO pad.
    Pin {
        /// GPIO port number.
        port: u8,
        /// Pin number within the port.
        pin: u8,
    },
    /// Timer counter and shared registers.
    Timer(u8),
    /// Timer compare channel.
    Channel(TimerChannel),
    /// PWM timer prescaler and reload.
    Period(u8),
    /// GPIO EXTI line.
    Exti(u8),
    /// NVIC interrupt vector.
    Interrupt(Irq),
    /// I²C controller.
    I2c(u8),
    /// SPI controller.
    Spi(u8),
    /// UART controller.
    Uart(u8),
    /// Physical DMA lane.
    Dma(DmaChannel),
    /// SPI transmit request.
    SpiTx(u8),
    /// UART receive request.
    UartRx(u8),
    /// Hardware timer gate.
    Gate {
        /// Timer driving the trigger input.
        deadline: u8,
        /// Timer gated by the trigger.
        drive: u8,
    },
}

/// Keep both owners in a collision so host diagnostics can name the consumers.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ResourceError {
    /// No supported route or register setting for this request.
    Unsupported {
        /// Consumer making the request.
        owner: &'static str,
        /// Unavailable resource.
        resource: Resource,
    },
    /// A prior claim prevents this assignment.
    Conflict {
        /// Consumer making the request.
        owner: &'static str,
        /// Consumer currently holding the resource.
        prior: &'static str,
        /// Unavailable resource.
        resource: Resource,
    },
}

/// Allocation state evaluated during product composition. Firmware consumes
/// the resulting routes and register values.
pub struct ResourceResolver {
    processor: Processor,
    clocks: Clocks,
    pins: [[Option<&'static str>; 16]; 8],
    timers: [TimerClaims; 18],
    exti_lines: [Option<&'static str>; 16],
    irqs: [Option<IrqClaim>; Irq::INDEX_COUNT],
    buses: [[Option<&'static str>; 7]; 3],
    dma: [[Option<&'static str>; 8]; 2],
}

impl ResourceResolver {
    /// Build a resolver for one processor and its selected clock tree.
    pub const fn new(processor: Processor, clocks: Clocks) -> Self {
        assert!(
            processor.external_irqs as usize <= Irq::INDEX_COUNT,
            "include the processor vector extent in the interrupt allocator"
        );
        let mut plan = Self {
            processor,
            clocks,
            pins: [[None; 16]; 8],
            timers: [TimerClaims::EMPTY; 18],
            exti_lines: [None; 16],
            irqs: [None; Irq::INDEX_COUNT],
            buses: [[None; 7]; 3],
            dma: [[None; 8]; 2],
        };
        if let Some(pads) = processor.hal.crystal_pads(clocks.oscillator) {
            let mut i = 0;
            while i < pads.len() {
                let (port, pin) = gpio(pads[i]);
                assert!(
                    plan.reserve_pin("HSE crystal", port, pin).is_ok(),
                    "invalid processor OSC_IN/OSC_OUT route"
                );
                i += 1;
            }
        }
        plan
    }

    const fn check_pin(&self, owner: &'static str, port: u8, pin: u8) -> Result<(), ResourceError> {
        let resource = Resource::Pin { port, pin };
        if !routes::has_gpio(self.processor.hal, port, pin) {
            return Err(ResourceError::Unsupported { owner, resource });
        }
        match self.pins[port as usize][pin as usize] {
            Some(prior) => Err(ResourceError::Conflict {
                owner,
                prior,
                resource,
            }),
            None => Ok(()),
        }
    }

    /// Reserve a pad for an attached signal.
    pub const fn reserve_pin(
        &mut self,
        owner: &'static str,
        port: u8,
        pin: u8,
    ) -> Result<(), ResourceError> {
        match self.check_pin(owner, port, pin) {
            Ok(()) => {
                self.pins[port as usize][pin as usize] = Some(owner);
                Ok(())
            }
            Err(error) => Err(error),
        }
    }
}

/// PWM, capture, cutoff and timebase all require timer identifiers.
pub const fn timer_instance(name: &str) -> u8 {
    match name.as_bytes() {
        [b'T', b'I', b'M', digits @ ..] => number(digits),
        _ => panic!("expected a TIM peripheral"),
    }
}

/// A serial connection can select an asynchronous port or a USART.
pub const fn uart_instance(name: &str) -> u8 {
    match name.as_bytes() {
        [b'U', b'A', b'R', b'T', digits @ ..] | [b'U', b'S', b'A', b'R', b'T', digits @ ..] => {
            number(digits)
        }
        _ => panic!("expected a UART or USART controller"),
    }
}

/// Decode a physical I²C controller.
pub const fn i2c_instance(name: &str) -> u8 {
    match name.as_bytes() {
        [b'I', b'2', b'C', digits @ ..] => number(digits),
        _ => panic!("expected an I2C controller"),
    }
}

/// Decode a physical SPI controller.
pub const fn spi_instance(name: &str) -> u8 {
    match name.as_bytes() {
        [b'S', b'P', b'I', digits @ ..] => number(digits),
        _ => panic!("expected an SPI controller"),
    }
}

const fn number(digits: &[u8]) -> u8 {
    match digits {
        [digit @ b'1'..=b'9'] => *digit - b'0',
        [tens @ b'1'..=b'9', units @ b'0'..=b'9'] => 10 * (*tens - b'0') + (*units - b'0'),
        _ => panic!("wiring peripheral identifier must end in an instance from 1 to 99"),
    }
}

/// Decode a GPIO pad token from a typed board declaration.
pub const fn gpio(name: &str) -> (u8, u8) {
    let text = name.as_bytes();
    assert!(
        text.len() == 3 || text.len() == 4,
        "GPIO must have a port letter and pin number"
    );
    assert!(
        text[0] == b'P' && text[1] >= b'A' && text[1] <= b'H',
        "invalid GPIO port token"
    );
    assert!(text[2] >= b'0' && text[2] <= b'9', "invalid GPIO pin token");
    let number = if text.len() == 4 {
        assert!(
            text[2] == b'1' && text[3] >= b'0' && text[3] <= b'5',
            "invalid GPIO pin number"
        );
        10 + text[3] - b'0'
    } else {
        text[2] - b'0'
    };
    (text[1] - b'A', number)
}

#[cfg(test)]
mod tests;
