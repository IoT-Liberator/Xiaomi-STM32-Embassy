//! One control decision for every scheduler. The caller supplies timed samples,
//! current interlocks and a borrowed view of the negotiated air sources.
//! CurveRun in curve_run.rs owns the Auto average, target and RPM ramp.
//! A previous output is reusable only until the earliest due transition.
//! For the path from demand to the timer, see apps/purifier/src/motor/interrupt.rs
//! and apps/purifier/src/motor/polled.rs. Both use purifier-core/src/motor.rs.
use crate::{CurveRun, Inputs};
use external_air::AirControl;
use purifier_core::{
    Controller, Mode,
    demand_ramp::CurveOutput,
    profile::{AirSample, Rpm},
};

/// Accumulated history. This must not be copied by an atomic radio SET.
pub struct Cycle {
    pub(super) curve: CurveRun,
    expires: u64,
}

/// Small published result, safe to copy along with a settings transaction.
#[derive(Clone, Copy, Default)]
pub struct Demand {
    /// Local curve state from the latest control pass.
    pub telemetry: CurveOutput,
    cached: Option<Rpm>,
}

impl Demand {
    /// A command or new source requires a decision before the next ramp tick.
    pub fn invalidate(&mut self) {
        self.cached = None;
    }
}

impl Cycle {
    /// Start stopped without carrying readings across reset.
    #[must_use]
    pub const fn new(now_ms: u64) -> Self {
        Self {
            curve: CurveRun::new(now_ms),
            expires: 0,
        }
    }

    /// The next mean or ramp tick.
    #[must_use]
    pub fn deadline(&self) -> u64 {
        self.curve.deadline()
    }

    /// Expire a disconnected peer before considering a cached Auto result.
    /// A stop, an interlock, a pending restore or a fixed speed always wins.
    /// Pass a fresh output on each event, or reuse it between input changes
    /// when a UART needs service between individual bytes.
    #[must_use]
    #[inline(always)]
    pub fn step<const N: usize>(
        &mut self,
        input: Inputs,
        local: AirSample,
        ctl: &mut Controller,
        air: AirControl<'_, N>,
        demand: &mut Demand,
    ) -> Option<Rpm> {
        let AirControl {
            update_hold,
            sources_retired,
            sources,
        } = air;
        let auto = input.nv_handed_over
            && !update_hold
            && !input.supervisor.inhibits()
            && ctl.settings().power
            && ctl.settings().mode == Mode::Auto;
        if auto
            && !sources_retired
            && let Some(rpm) = demand.cached
            && input.now_ms < self.expires
            && input.now_ms < self.deadline()
        {
            return Some(rpm);
        }
        self.expires = sources
            .as_deref()
            .filter(|s| s.enabled())
            .map_or(u64::MAX, |s| s.deadline(input.now_ms));
        let (rpm, telemetry) =
            self.curve
                .step_with_sources(input, local, ctl, update_hold, sources);
        demand.telemetry = telemetry;
        demand.cached = rpm.filter(|_| auto);
        rpm
    }
}
