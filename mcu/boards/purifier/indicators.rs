//! Fitted air and key indicators, and their shared PWM timers.
//! The HAL applies the resolved channels in purifier-boards/src/drivers/lights/mod.rs.
//! Its bind_indicators! macro writes the timer registers and connects the pads.

use processors::resources::{
    PwmPeriod, PwmResolution, ResourceError, ResourceResolver, Selection, TimerChannel, gpio,
};

/// Brightness denominator used by the panel's electrical contract.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Duty {
    /// A 100% command uses the reload value.
    Reload,
    /// A 100% command uses the full period.
    Period,
}

impl Duty {
    /// Compare value for the maximum requested brightness.
    pub const fn full_scale(self, steps: u32) -> u32 {
        match self {
            Self::Reload => steps - 1,
            Self::Period => steps,
        }
    }
}

/// One physical timer output pad.
#[derive(Clone, Copy, Debug)]
pub struct Output {
    /// Role used by diagnostics and virtual board attachment.
    pub role: &'static str,
    /// GPIO peripheral identifier.
    pub pin: &'static str,
    /// One-based hardware output-compare channel.
    pub channel: u8,
    /// Brightness field in the panel update. An inactive output keeps its
    /// declared alternate function but has no compare output enabled.
    pub lamp: Option<usize>,
}

/// Outputs sharing one timer counter and reload value.
#[derive(Clone, Copy, Debug)]
pub struct Bank {
    /// Hardware timer instance.
    pub timer: u8,
    /// PWM carrier in cycles per second.
    pub carrier_hz: u32,
    /// Required or preferred ticks per period.
    pub resolution: PwmResolution,
    /// Rule for converting brightness to compare ticks.
    pub duty: Duty,
    /// Pads routed to this timer.
    pub outputs: &'static [Output],
}

/// Three air brightness fields followed by two key brightness fields.
pub const LAMPS: usize = 5;

/// Register values and alternate functions for a fitted PWM bank.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Timer {
    /// Resolved prescaler and counter period.
    pub period: PwmPeriod,
    /// Rule for converting brightness to compare ticks.
    pub duty: Duty,
    af: [Option<u8>; 4],
}

impl Timer {
    /// Alternate function of an attached channel.
    pub const fn af(self, channel: u8) -> u8 {
        self.af[(channel - 1) as usize].expect("indicator channel was resolved")
    }
}

/// Whether the assembly can drive the requested panel brightness field.
pub const fn drives(banks: &[Bank], lamp: usize) -> bool {
    let mut i = 0;
    while i < banks.len() {
        let outputs = banks[i].outputs;
        let mut j = 0;
        while j < outputs.len() {
            if let Some(slot) = outputs[j].lamp
                && slot == lamp
            {
                return true;
            }
            j += 1;
        }
        i += 1;
    }
    false
}

/// Indicator allocations for up to five independent brightness fields.
#[derive(Clone, Copy, Debug)]
pub struct Resolved {
    timers: [Option<(u8, Timer)>; LAMPS],
}

impl Resolved {
    /// Register configuration for a fitted timer.
    pub const fn timer(self, instance: u8) -> Option<Timer> {
        let mut i = 0;
        while i < self.timers.len() {
            if let Some((id, timer)) = self.timers[i]
                && id == instance
            {
                return Some(timer);
            }
            i += 1;
        }
        None
    }
}

/// Claim fitted outputs alongside the board's other timer and GPIO users.
pub const fn resolve(
    banks: &[Bank],
    resolver: &mut ResourceResolver,
) -> Result<Resolved, ResourceError> {
    let mut resolved = Resolved {
        timers: [None; LAMPS],
    };
    let mut lamps = [false; LAMPS];
    let mut i = 0;
    while i < banks.len() {
        let bank = banks[i];
        assert!(
            resolved.timer(bank.timer).is_none(),
            "declare all indicators for a timer together",
        );
        let mut period = None;
        let mut af = [None; 4];
        let mut has_lamp = false;
        let mut j = 0;
        while j < bank.outputs.len() {
            let output = bank.outputs[j];
            if let Some(lamp) = output.lamp {
                assert!(
                    lamp < LAMPS,
                    "indicator references a nonexistent brightness field"
                );
                assert!(
                    !lamps[lamp],
                    "indicator brightness field was assigned twice"
                );
                lamps[lamp] = true;
                has_lamp = true;
            }
            let (port, pin) = gpio(output.pin);
            match resolver.pwm(
                output.role,
                port,
                pin,
                // Keep the declared counter and its channel group together.
                // A second AF on the pad need not share this carrier or IRQ.
                Selection::On(TimerChannel {
                    timer: bank.timer,
                    channel: output.channel,
                }),
                bank.carrier_hz,
                bank.resolution,
            ) {
                Ok(route) => {
                    period = Some(route.period);
                    af[(output.channel - 1) as usize] = Some(route.af);
                }
                Err(error) => return Err(error),
            }
            j += 1;
        }
        assert!(
            has_lamp,
            "an indicator bank requires at least one active channel"
        );
        resolved.timers[i] = Some((
            bank.timer,
            Timer {
                period: period.expect("indicator bank has an active channel"),
                duty: bank.duty,
                af,
            },
        ));
        i += 1;
    }
    Ok(resolved)
}

/// Electrical roles select fields in the panel update. Some boards expose a
/// calibrated mix without evidence for the colour of each individual die.
pub const fn lamp(role: &str) -> Option<usize> {
    match role.as_bytes() {
        b"green" | b"air_primary" => Some(0),
        b"orange" | b"air_secondary" => Some(1),
        b"red" | b"air_tertiary" => Some(2),
        b"key_primary" => Some(3),
        b"key_secondary" => Some(4),
        b"inactive" => None,
        _ => panic!("unknown indicator role"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::boards::{AC_M6_B01, AC_M15_SC_B01, Board, MB5_BOARD, MEB1_BOARD, ZA1_BOARD};

    fn plan(board: &Board) -> Resolved {
        let mut resolver = ResourceResolver::new(*board.processor, board.clocks);
        resolve(board.indicators, &mut resolver).unwrap()
    }

    fn assert_period(plan: Resolved, id: u8, prescaler: u16, arr: u32, full: u32) {
        let timer = plan.timer(id).unwrap();
        assert_eq!(timer.period.prescaler, prescaler, "TIM{id} PSC");
        assert_eq!(timer.period.steps - 1, arr, "TIM{id} ARR");
        assert_eq!(
            timer.duty.full_scale(timer.period.steps),
            full,
            "TIM{id} compare at maximum brightness",
        );
    }

    #[test]
    fn production_carriers_and_duty_keep_the_validated_timer_registers() {
        let mb3 = plan(&AC_M6_B01);
        for id in [3, 13, 14] {
            assert_period(mb3, id, 7, 699, 699);
        }

        let meb1 = plan(&MEB1_BOARD);
        assert_period(meb1, 1, 719, 999, 1000);
        assert_period(meb1, 2, 359, 999, 1000);
        assert_period(meb1, 8, 719, 999, 1000);

        assert_period(plan(&MB5_BOARD), 3, 71, 999, 1000);
        assert_period(plan(&AC_M15_SC_B01), 1, 71, 999, 1000);
        assert_period(plan(&ZA1_BOARD), 3, 119, 999, 1000);
    }

    #[test]
    fn disabled_compare_pads_are_still_allocated() {
        for (board, pin) in [(MB5_BOARD, "PA7"), (AC_M15_SC_B01, "PA9")] {
            let mut resolver = ResourceResolver::new(*board.processor, board.clocks);
            resolve(board.indicators, &mut resolver).unwrap();
            let disabled = board.indicators[0]
                .outputs
                .iter()
                .find(|output| output.pin == pin)
                .unwrap();
            assert_eq!(disabled.lamp, None);
            let (port, pin) = gpio(pin);
            assert!(matches!(
                resolver.reserve_pin("second GPIO user", port, pin),
                Err(ResourceError::Conflict { prior, .. }) if prior == disabled.role
            ));
        }
    }
}
