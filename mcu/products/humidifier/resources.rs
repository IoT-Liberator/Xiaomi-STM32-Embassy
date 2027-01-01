//! Check observed CA4 connections using a compatible register map. No
//! physical drive, timing, loader, or exact silicon identity is inferred.
use humidifier_boards::{Board, UartTiming};
use processors::{
    resources::{ResourceError, ResourceResolver},
    stm32f030::STM32F030C8,
};

/// Resolved facts suitable for host inspection of a partial product.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Resources {
    /// Compatible processor description used to check the observations.
    pub reference_map: processors::PeripheralMap,
    /// Radio timing derived from the observed nominal clocks and rate.
    pub radio: UartTiming,
    /// Auxiliary port timing, independent of the unidentified peer.
    pub auxiliary: UartTiming,
}

macro_rules! claim {
    ($result:expr) => {
        if let Err(error) = $result {
            return Err(error);
        }
    };
}

impl super::ProductSpec {
    /// Check the electrically evidenced subset without an executable plan.
    ///
    /// # Errors
    /// An observed route is incompatible with the model or already allocated.
    pub const fn resolve_resources(&self) -> Result<Resources, ResourceError> {
        resolve(self.board)
    }
}

const fn resolve(board: &Board) -> Result<Resources, ResourceError> {
    let model = STM32F030C8;
    let mut plan = ResourceResolver::new(model, board.clocks);

    let serial = [board.radio_uart, board.auxiliary_uart];
    let owners = ["radio interface", "auxiliary serial interface"];
    let mut index = 0;
    while index < serial.len() {
        let uart = serial[index];
        let owner = owners[index];
        claim!(plan.reserve_uart(owner, uart.instance));
        let (port, pin) = uart.tx.port_pad();
        claim!(plan.reserve_pin(owner, port, pin));
        let (port, pin) = uart.rx.port_pad();
        claim!(plan.reserve_pin(owner, port, pin));
        index += 1;
    }

    let buses = [board.climate_and_eeprom, board.auxiliary_i2c];
    let owners = ["storage and climate bus", "auxiliary two-wire bus"];
    let mut index = 0;
    while index < buses.len() {
        let bus = buses[index];
        let owner = owners[index];
        if let Some((instance, _)) = bus.peripheral {
            claim!(plan.reserve_i2c(owner, instance));
        }
        let (port, pin) = bus.scl.port_pad();
        claim!(plan.reserve_pin(owner, port, pin));
        let (port, pin) = bus.sda.port_pad();
        claim!(plan.reserve_pin(owner, port, pin));
        index += 1;
    }

    // The IRQ, pulse, and PWM observations establish pads. Evidence is not
    // sufficient to select NVIC urgency, a timer channel, or clock counts.
    let pins = [
        ("observed external interrupt", board.auxiliary_interrupt),
        ("display interface", board.display.clock),
        ("display interface", board.display.data),
        ("display interface", board.display.strobe),
        ("observed toggled output", board.toggled_output),
        ("observed pulse input", board.pulse_input),
        ("observed audible PWM", board.audible_pwm),
    ];
    let mut index = 0;
    while index < pins.len() {
        let (owner, pad) = pins[index];
        let (port, pin) = pad.port_pad();
        claim!(plan.reserve_pin(owner, port, pin));
        index += 1;
    }
    let mut outputs = board.sequenced_outputs.as_slice();
    while let [output, rest @ ..] = outputs {
        let (port, pin) = output.port_pad();
        claim!(plan.reserve_pin("observed sequenced circuit", port, pin));
        outputs = rest;
    }
    Ok(Resources {
        reference_map: model.hal,
        radio: board.radio_timing(),
        auxiliary: board.auxiliary_timing(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use humidifier_boards::CA4_BOARD;
    use processors::resources::Resource;

    #[test]
    fn independent_uart_dividers_follow_the_observed_rates() {
        let resources = resolve(&CA4_BOARD).unwrap();
        assert_eq!(resources.radio.brr, 417);
        assert_eq!(resources.auxiliary.brr, 5000);
    }

    #[test]
    fn software_buses_cannot_claim_another_interfaces_pad() {
        let mut board = CA4_BOARD;
        board.auxiliary_i2c.scl = board.climate_and_eeprom.scl;
        assert_eq!(
            resolve(&board),
            Err(ResourceError::Conflict {
                owner: "auxiliary two-wire bus",
                prior: "storage and climate bus",
                resource: Resource::Pin { port: 1, pin: 10 },
            }),
        );
    }

    #[test]
    fn an_unknown_peer_cannot_share_the_radio_controller() {
        let mut board = CA4_BOARD;
        board.auxiliary_uart.instance = board.radio_uart.instance;
        assert!(matches!(
            resolve(&board),
            Err(ResourceError::Conflict {
                prior: "radio interface",
                resource: Resource::Uart(1),
                ..
            }),
        ));
    }
}
