//! Validate the fan probe's active ownership against a compatible register
//! map. The model is a check on the observations, not a silicon identification.
use fan_boards::{Board, UartTiming};
use processors::{
    resources::{Resource, ResourceError, ResourceResolver, Selection, TimerChannel},
    stm32f030::STM32F030C8,
};

/// Resolved facts suitable for host inspection of a partial product.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Resources {
    /// Compatible processor description used to check the observations.
    pub reference_map: processors::PeripheralMap,
    /// UART timing derived from the observed nominal clocks and rate.
    pub radio: UartTiming,
    /// Observed input capture with the timer and pad reserved.
    pub capture: fan_boards::TimerChannel,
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
    claim!(plan.reserve_uart("radio interface", board.radio_uart.instance));
    let (port, pin) = board.radio_uart.tx.port_pad();
    claim!(plan.reserve_pin("radio interface", port, pin));
    let (port, pin) = board.radio_uart.rx.port_pad();
    claim!(plan.reserve_pin("radio interface", port, pin));

    let buses = [Some(board.main_i2c), board.display_i2c.value()];
    let owners = ["storage and climate bus", "display bus"];
    let mut index = 0;
    while index < buses.len() {
        if let Some(bus) = buses[index] {
            let owner = owners[index];
            if let Some((instance, _)) = bus.peripheral {
                claim!(plan.reserve_i2c(owner, instance));
            }
            let (port, pin) = bus.scl.port_pad();
            claim!(plan.reserve_pin(owner, port, pin));
            let (port, pin) = bus.sda.port_pad();
            claim!(plan.reserve_pin(owner, port, pin));
        }
        index += 1;
    }

    let (port, pin) = board.adc_input.0.port_pad();
    claim!(plan.reserve_pin("observed analog input", port, pin));
    let mut outputs = board.oscillation_pins.as_slice();
    while let [output, rest @ ..] = outputs {
        let (port, pin) = output.port_pad();
        claim!(plan.reserve_pin("oscillation circuit", port, pin));
        outputs = rest;
    }

    // An observed capture reserves the timer and pad. It establishes no
    // actuator, signal scaling or setting for any other compare channel.
    let capture = board.timer_capture;
    claim!(plan.reserve_timer("observed capture", capture.timer));
    let (port, pin) = capture.pin.port_pad();
    claim!(plan.reserve_pin("observed capture", port, pin));

    let mut waveforms = board.timer_outputs;
    while let [route, rest @ ..] = waveforms {
        let owner = "observed timer output";
        let (port, pin) = route.pin.port_pad();
        let channel = TimerChannel {
            timer: route.timer,
            channel: route.channel,
        };
        match plan.timer_output(owner, port, pin, Selection::On(channel)) {
            Ok(output) if output.af == route.alternate_function => {}
            Ok(_) => {
                return Err(ResourceError::Unsupported {
                    owner,
                    resource: Resource::Channel(channel),
                });
            }
            Err(error) => return Err(error),
        }
        waveforms = rest;
    }
    Ok(Resources {
        reference_map: model.hal,
        radio: board.radio_timing(),
        capture,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use fan_boards::{ZA3_BOARD, ZA4_BOARD, ZA5_BOARD};

    #[test]
    fn all_observed_fans_fit_the_compatible_resource_model() {
        for board in [ZA3_BOARD, ZA4_BOARD, ZA5_BOARD] {
            assert_eq!(resolve(&board).unwrap().radio.brr, 417);
        }
    }

    #[test]
    fn probe_resources_are_exclusive_even_under_one_physical_owner() {
        let mut board = ZA3_BOARD;
        board.oscillation_pins[1] = board.oscillation_pins[0];
        assert_eq!(
            resolve(&board),
            Err(ResourceError::Conflict {
                owner: "oscillation circuit",
                prior: "oscillation circuit",
                resource: Resource::Pin { port: 0, pin: 9 },
            }),
        );
    }

    #[test]
    fn a_device_cannot_steal_the_radio_rx_pad() {
        let mut board = ZA5_BOARD;
        board.adc_input.0 = board.radio_uart.rx;
        assert!(matches!(
            resolve(&board),
            Err(ResourceError::Conflict {
                prior: "radio interface",
                resource: Resource::Pin { port: 1, pin: 7 },
                ..
            })
        ));
    }
}
