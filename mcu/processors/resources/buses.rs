//! Physical controller ownership and DMA request routing.
use super::{
    Irq, PeripheralMap, Resource, ResourceError, ResourceResolver, Selection, routes, uart_irq,
};

/// Physical DMA lane. F4 uses streams, F0/AFIO parts use channels.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DmaChannel {
    /// One-based DMA controller number.
    pub controller: u8,
    /// Timer-independent DMA lane number from the reference manual.
    pub channel: u8,
}

/// A routed DMA request and its interrupt. F4 uses the request multiplexer.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DmaRoute {
    /// Selected stream or channel.
    pub channel: DmaChannel,
    /// Request selection on multiplexed controllers.
    pub request: Option<u8>,
    /// External interrupt vector.
    pub irq: Irq,
}

impl DmaRoute {
    /// Interrupt name exposed by the register adapter, including shared
    /// channel vectors on STM32F0.
    pub const fn irq_name(self) -> &'static str {
        match (
            self.channel.controller,
            self.channel.channel,
            self.request,
            self.irq.0,
        ) {
            (1, 4, Some(0), 15) => "DMA1_STREAM4",
            (1, 5, None, 15) => "DMA1_CHANNEL5",
            (1, 3, None, 10) => "DMA1_CHANNEL2_3",
            (1, 5, None, 11) => "DMA1_CHANNEL4_5",
            _ => panic!("DMA route has no interrupt name on the supported maps"),
        }
    }
}

impl ResourceResolver {
    /// Reserve a physical I²C controller. Sharing devices on one bus requires
    /// a single controller owner and transaction arbitration within that owner.
    pub const fn reserve_i2c(
        &mut self,
        owner: &'static str,
        instance: u8,
    ) -> Result<(), ResourceError> {
        let present = match self.processor.hal {
            PeripheralMap::Stm32f412re => matches!(instance, 1..=3),
            _ => matches!(instance, 1..=2),
        };
        self.claim_bus(owner, Resource::I2c(instance), 0, instance, present)
    }

    /// Reserve a physical SPI controller.
    pub const fn reserve_spi(
        &mut self,
        owner: &'static str,
        instance: u8,
    ) -> Result<(), ResourceError> {
        let present = match self.processor.hal {
            PeripheralMap::Stm32f412re => matches!(instance, 1..=5),
            PeripheralMap::Stm32f030c8 => matches!(instance, 1..=2),
            _ => matches!(instance, 1..=3),
        };
        self.claim_bus(owner, Resource::Spi(instance), 1, instance, present)
    }

    /// Reserve a physical UART controller.
    pub const fn reserve_uart(
        &mut self,
        owner: &'static str,
        instance: u8,
    ) -> Result<(), ResourceError> {
        self.claim_bus(
            owner,
            Resource::Uart(instance),
            2,
            instance,
            uart_irq(self.processor.hal, instance).is_some(),
        )
    }

    const fn claim_bus(
        &mut self,
        owner: &'static str,
        resource: Resource,
        kind: usize,
        instance: u8,
        present: bool,
    ) -> Result<(), ResourceError> {
        if !present {
            return Err(ResourceError::Unsupported { owner, resource });
        }
        let claim = &mut self.buses[kind][instance as usize];
        if let Some(prior) = *claim {
            return Err(ResourceError::Conflict {
                owner,
                prior,
                resource,
            });
        }
        *claim = Some(owner);
        Ok(())
    }

    /// Reserve the DMA transmit lane for a physical SPI instance.
    pub const fn spi_tx_dma(
        &mut self,
        owner: &'static str,
        instance: u8,
        selection: Selection<DmaChannel>,
    ) -> Result<DmaRoute, ResourceError> {
        self.claim_dma(
            owner,
            Resource::SpiTx(instance),
            routes::spi_tx_dma(self.processor.hal, instance),
            selection,
        )
    }

    /// Reserve the DMA receive lane for a physical UART instance.
    pub const fn uart_rx_dma(
        &mut self,
        owner: &'static str,
        instance: u8,
        selection: Selection<DmaChannel>,
    ) -> Result<DmaRoute, ResourceError> {
        self.claim_dma(
            owner,
            Resource::UartRx(instance),
            routes::uart_rx_dma(self.processor.hal, instance),
            selection,
        )
    }

    const fn claim_dma(
        &mut self,
        owner: &'static str,
        resource: Resource,
        route: Option<DmaRoute>,
        selection: Selection<DmaChannel>,
    ) -> Result<DmaRoute, ResourceError> {
        let Some(route) = route else {
            return Err(ResourceError::Unsupported { owner, resource });
        };
        let lane = route.channel;
        if let Selection::On(required) = selection
            && (required.controller != lane.controller || required.channel != lane.channel)
        {
            return Err(ResourceError::Unsupported {
                owner,
                resource: Resource::Dma(required),
            });
        }
        let claim = &mut self.dma[(lane.controller - 1) as usize][lane.channel as usize];
        if let Some(prior) = *claim {
            return Err(ResourceError::Conflict {
                owner,
                prior,
                resource: Resource::Dma(lane),
            });
        }
        *claim = Some(owner);
        Ok(route)
    }
}
