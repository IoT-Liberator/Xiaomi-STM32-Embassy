//! The pass of Elite, 4, 4 Pro and Smartmi, whose speeds are in RPM and whose Auto also follows
//! the coarse particles. `app-purifier` calls it.
use crate::Inputs;
use crate::curve_run::CurveRun;
use crate::fresh_readings::{Readings, Sensors};
use core::num::NonZeroU32;
use link_service::{CurveOutput, Front};
use purifier_core::air::Fresh;
use purifier_core::profile::{AirSample, Rpm};
use purifier_core::{Controller, Instant};
use purifier_sensors::pm::CoarseIndex;

/// Thread-mode state for nominal RPM products. The board converts only after
/// independent motor supervision. No integer Hz conversion or v17 overrides.
pub struct NominalCycle {
    sensors: Sensors,
    coarse: Fresh<CoarseIndex>,
    curve: CurveRun,
}

/// Fresh measurements and a request in the same units as the product table.
pub struct NominalEffects {
    /// None means stop.
    pub rpm: Option<Rpm>,
    /// Independent observations used by Auto.
    pub air: AirSample,
    /// Temperature in tenths of a degree and relative humidity in permille.
    pub th: Option<(i16, u16)>,
    /// PM silence timeout.
    pub pm_fault: bool,
    /// Climate silence timeout.
    pub th_fault: bool,
    /// Curve telemetry.
    pub curve_out: CurveOutput,
}

impl NominalCycle {
    /// Both particulate channels use the particulate sensor's expiry interval.
    #[must_use]
    pub fn new(pm_stale_ms: NonZeroU32, th_stale_ms: NonZeroU32) -> Self {
        Self {
            sensors: Sensors::new(pm_stale_ms, th_stale_ms),
            coarse: Fresh::new(pm_stale_ms),
            curve: CurveRun::new(0),
        }
    }

    /// Earliest protocol or measurement transition.
    #[must_use]
    pub fn deadline(&self, now: Instant, link_deadline_ms: u64) -> u64 {
        let at = self.sensors.deadline(now, link_deadline_ms);
        self.coarse
            .next_change(now)
            .map_or(at, |t| at.min(t.as_millis()))
    }

    /// Use the same mailbox and interlock contract as the cycle of the 3H.
    pub fn step(
        &mut self,
        input: Inputs,
        coarse: Option<(u64, CoarseIndex)>,
        ctl: &mut Controller,
        link: &Front,
    ) -> NominalEffects {
        let Readings {
            pm,
            th,
            pm_fault,
            th_fault,
        } = self.sensors.update(input);
        if let Some((at, value)) = coarse {
            self.coarse.update(Instant::from_millis(at), value);
        }
        let air = AirSample {
            pm25: pm,
            coarse: self
                .coarse
                .current(Instant::from_millis(input.now_ms))
                .map(|v| u16::from(v.get())),
        };
        let stepped = ctl.demand_rpm(input.now_ms, air).map_or(0, Rpm::get);
        let floor = ctl.coarse_floor(air);
        let (demand, curve_out) = self.curve.step(input, ctl, link, stepped, floor);
        let rpm = Rpm::new(demand).filter(|_| input.nv_handed_over);
        NominalEffects {
            rpm,
            air,
            th,
            pm_fault,
            th_fault,
            curve_out,
        }
    }
}
