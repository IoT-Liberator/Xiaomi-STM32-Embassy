//! Timers, output routing, shared PWM periods, and drive cutoff gates.
use super::{Irq, IrqClaim, Resource, ResourceError, ResourceResolver, Selection, routes};

/// One-based timer and output compare channel numbers.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TimerChannel {
    /// Timer instance.
    pub timer: u8,
    /// One-based compare channel.
    pub channel: u8,
}

/// A routed timer output. AF zero denotes the default route on AFIO parts.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TimerOutput {
    /// Selected timer output channel.
    pub timer: TimerChannel,
    /// Alternate-function selector.
    pub af: u8,
}

/// Duty resolution at the required exact carrier frequency.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PwmResolution {
    /// Require this number of counter steps.
    Exact(u32),
    /// Use the highest attainable resolution up to this limit.
    Prefer(u32),
}

/// The shared registers affecting every PWM channel of one timer.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PwmPeriod {
    /// Hardware PSC setting, one less than the clock divisor.
    pub prescaler: u16,
    /// Number of counter ticks in a full cycle. ARR is one less.
    pub steps: u32,
}

impl PwmPeriod {
    const fn matches(self, other: Self) -> bool {
        self.prescaler == other.prescaler && self.steps == other.steps
    }

    /// Keep the exact carrier. A preference may reduce duty resolution.
    pub const fn resolve(timer_hz: u32, carrier: u32, resolution: PwmResolution) -> Option<Self> {
        let (steps, exact) = match resolution {
            PwmResolution::Exact(steps) => (steps, true),
            PwmResolution::Prefer(steps) => (steps, false),
        };
        match bus_config::pwm_period(timer_hz, carrier, steps, exact) {
            Some((prescaler, steps)) => Some(Self { prescaler, steps }),
            None => None,
        }
    }
}

/// A PWM channel and its timer period.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PwmRoute {
    /// Selected timer output channel.
    pub timer: TimerChannel,
    /// Alternate-function selector.
    pub af: u8,
    /// Shared carrier and duty-resolution registers.
    pub period: PwmPeriod,
}

/// The gate input on the drive and update interrupt on the deadline timer.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct GateRoute {
    /// ITR selection on the drive timer.
    pub trigger: u8,
    /// Update vector of the deadline timer.
    pub deadline_irq: Irq,
}

#[derive(Clone, Copy)]
pub(super) struct TimerClaims {
    owner: Option<&'static str>,
    period: Option<PwmPeriod>,
    channels: [Option<&'static str>; 4],
}

impl TimerClaims {
    pub(super) const EMPTY: Self = Self {
        owner: None,
        period: None,
        channels: [None; 4],
    };
}

impl ResourceResolver {
    /// Reserve an entire timer for a single owner.
    pub const fn reserve_timer(
        &mut self,
        owner: &'static str,
        timer: u8,
    ) -> Result<(), ResourceError> {
        if !routes::has_timer(self.processor.hal, timer) {
            return Err(ResourceError::Unsupported {
                owner,
                resource: Resource::Timer(timer),
            });
        }
        let claims = &mut self.timers[timer as usize];
        if let Some(prior) = claims.owner {
            return Err(ResourceError::Conflict {
                owner,
                prior,
                resource: Resource::Timer(timer),
            });
        }
        claims.owner = Some(owner);
        Ok(())
    }

    /// Route a timer channel whose owner changes the period independently.
    pub const fn timer_output(
        &mut self,
        owner: &'static str,
        port: u8,
        pin: u8,
        selection: Selection<TimerChannel>,
    ) -> Result<TimerOutput, ResourceError> {
        self.claim_output(owner, port, pin, selection, None)
    }

    /// Route one PWM output with an exact carrier and share compatible periods.
    pub const fn pwm(
        &mut self,
        owner: &'static str,
        port: u8,
        pin: u8,
        selection: Selection<TimerChannel>,
        carrier: u32,
        resolution: PwmResolution,
    ) -> Result<PwmRoute, ResourceError> {
        let period = match PwmPeriod::resolve(self.clocks.timer, carrier, resolution) {
            Some(period) => period,
            None => {
                let timer = match selection {
                    Selection::On(route) | Selection::Prefer(route) => route.timer,
                    Selection::Any => 0,
                };
                return Err(ResourceError::Unsupported {
                    owner,
                    resource: Resource::Period(timer),
                });
            }
        };
        match self.claim_output(owner, port, pin, selection, Some(period)) {
            Ok(output) => Ok(PwmRoute {
                timer: output.timer,
                af: output.af,
                period,
            }),
            Err(error) => Err(error),
        }
    }

    const fn claim_output(
        &mut self,
        owner: &'static str,
        port: u8,
        pin: u8,
        selection: Selection<TimerChannel>,
        period: Option<PwmPeriod>,
    ) -> Result<TimerOutput, ResourceError> {
        if let Err(error) = self.check_pin(owner, port, pin) {
            return Err(error);
        }
        if let Selection::On(channel) | Selection::Prefer(channel) = selection {
            let resource = Resource::Channel(channel);
            let result = match routes::output_af(self.processor.hal, port, pin, channel) {
                Some(af) => {
                    self.try_output(owner, port, pin, TimerOutput { timer: channel, af }, period)
                }
                None => Err(ResourceError::Unsupported { owner, resource }),
            };
            if result.is_ok() || matches!(selection, Selection::On(_)) {
                return result;
            }
        }
        let mut first_error = ResourceError::Unsupported {
            owner,
            resource: Resource::Pin { port, pin },
        };
        let mut timer = 1;
        while timer < self.timers.len() as u8 {
            let mut channel = 1;
            while channel <= 4 {
                let route = TimerChannel { timer, channel };
                if let Some(af) = routes::output_af(self.processor.hal, port, pin, route) {
                    match self.try_output(
                        owner,
                        port,
                        pin,
                        TimerOutput { timer: route, af },
                        period,
                    ) {
                        Ok(output) => return Ok(output),
                        Err(error) => {
                            if !matches!(first_error, ResourceError::Conflict { .. }) {
                                first_error = error;
                            }
                        }
                    }
                }
                channel += 1;
            }
            timer += 1;
        }
        Err(first_error)
    }

    const fn try_output(
        &mut self,
        owner: &'static str,
        port: u8,
        pin: u8,
        output: TimerOutput,
        period: Option<PwmPeriod>,
    ) -> Result<TimerOutput, ResourceError> {
        let timer = output.timer.timer;
        let channel = (output.timer.channel - 1) as usize;
        let claims = &mut self.timers[timer as usize];
        if let Some(prior) = claims.owner {
            let resource = match (claims.period, period) {
                (Some(existing), Some(requested)) if existing.matches(requested) => {
                    match claims.channels[channel] {
                        Some(prior) => {
                            return Err(ResourceError::Conflict {
                                owner,
                                prior,
                                resource: Resource::Channel(output.timer),
                            });
                        }
                        None => None,
                    }
                }
                (Some(_), Some(_)) => Some(Resource::Period(timer)),
                _ => Some(Resource::Timer(timer)),
            };
            if let Some(resource) = resource {
                return Err(ResourceError::Conflict {
                    owner,
                    prior,
                    resource,
                });
            }
        } else {
            claims.owner = Some(owner);
            claims.period = period;
        }
        claims.channels[channel] = Some(owner);
        self.pins[port as usize][pin as usize] = Some(owner);
        Ok(output)
    }

    /// Resolve and reserve the independent cutoff timer and its interrupt.
    /// The drive channel itself must already have been assigned.
    pub const fn gate(
        &mut self,
        owner: &'static str,
        drive: TimerChannel,
        deadline: u8,
    ) -> Result<GateRoute, ResourceError> {
        let resource = Resource::Gate {
            deadline,
            drive: drive.timer,
        };
        let Some(route) = routes::gate(self.processor.hal, drive.timer, deadline) else {
            return Err(ResourceError::Unsupported { owner, resource });
        };
        if drive.channel == 0
            || drive.channel > 4
            || self.timers[drive.timer as usize].channels[(drive.channel - 1) as usize].is_none()
            || self.timers[drive.timer as usize].period.is_some()
        {
            return Err(ResourceError::Unsupported { owner, resource });
        }
        if let Err(error) = self.check_irq(owner, route.deadline_irq, 0, false) {
            return Err(error);
        }
        if let Err(error) = self.reserve_timer(owner, deadline) {
            return Err(error);
        }
        self.irqs[route.deadline_irq.0 as usize] = Some(IrqClaim::Exclusive(owner));
        Ok(route)
    }
}
