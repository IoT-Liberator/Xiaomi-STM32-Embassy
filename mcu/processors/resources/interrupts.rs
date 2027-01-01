//! GPIO interrupt lines and interrupt vector ownership.
use super::{PeripheralMap, Resource, ResourceError, ResourceResolver, routes};

/// External NVIC interrupt number, excluding the core exception vectors.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Irq(pub u8);

impl Irq {
    // Size the scratch plan for the largest supported vector table. Each
    // processor keeps its own (possibly smaller) valid external IRQ range.
    pub(super) const INDEX_COUNT: usize = {
        let chips = [
            crate::stm32f030::STM32F030C8,
            crate::stm32f412::STM32F412RE,
            crate::gd32f30x::GD32F30X_RC,
            crate::gd32f30x::GD32F30X_RE,
        ];
        let mut maximum = 0;
        let mut index = 0;
        while index < chips.len() {
            if chips[index].external_irqs > maximum {
                maximum = chips[index].external_irqs;
            }
            index += 1;
        }
        maximum as usize
    };
}

/// A GPIO interrupt line and the NVIC vector serving it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ExtiRoute {
    /// EXTI input number.
    pub line: u8,
    /// External interrupt vector.
    pub irq: Irq,
}

#[derive(Clone, Copy)]
pub(super) enum IrqClaim {
    Exclusive(&'static str),
    Exti { owner: &'static str, priority: u8 },
}

impl ResourceResolver {
    /// Reserve an interrupt for one handler with a specific urgency.
    pub const fn reserve_irq(
        &mut self,
        owner: &'static str,
        irq: Irq,
        priority: u8,
    ) -> Result<(), ResourceError> {
        match self.check_irq(owner, irq, priority, false) {
            Ok(()) => {
                self.irqs[irq.0 as usize] = Some(IrqClaim::Exclusive(owner));
                Ok(())
            }
            Err(error) => Err(error),
        }
    }

    pub(super) const fn check_irq(
        &self,
        owner: &'static str,
        irq: Irq,
        priority: u8,
        exti: bool,
    ) -> Result<(), ResourceError> {
        let resource = Resource::Interrupt(irq);
        let levels = if matches!(self.processor.hal, PeripheralMap::Stm32f030c8) {
            4
        } else {
            16
        };
        if irq.0 as u32 >= self.processor.external_irqs || priority >= levels {
            return Err(ResourceError::Unsupported { owner, resource });
        }
        match self.irqs[irq.0 as usize] {
            None => Ok(()),
            Some(IrqClaim::Exti {
                priority: previous, ..
            }) if exti && previous == priority => Ok(()),
            Some(IrqClaim::Exclusive(prior) | IrqClaim::Exti { owner: prior, .. }) => {
                Err(ResourceError::Conflict {
                    owner,
                    prior,
                    resource,
                })
            }
        }
    }

    /// Reserve the GPIO, its EXTI line, and the shared vector at one urgency.
    pub const fn exti(
        &mut self,
        owner: &'static str,
        port: u8,
        pin: u8,
        priority: u8,
    ) -> Result<ExtiRoute, ResourceError> {
        if let Err(error) = self.check_pin(owner, port, pin) {
            return Err(error);
        }
        if let Some(prior) = self.exti_lines[pin as usize] {
            return Err(ResourceError::Conflict {
                owner,
                prior,
                resource: Resource::Exti(pin),
            });
        }
        let irq = routes::exti_irq(self.processor.hal, pin);
        if let Err(error) = self.check_irq(owner, irq, priority, true) {
            return Err(error);
        }
        self.pins[port as usize][pin as usize] = Some(owner);
        self.exti_lines[pin as usize] = Some(owner);
        if self.irqs[irq.0 as usize].is_none() {
            self.irqs[irq.0 as usize] = Some(IrqClaim::Exti { owner, priority });
        }
        Ok(ExtiRoute { line: pin, irq })
    }
}
