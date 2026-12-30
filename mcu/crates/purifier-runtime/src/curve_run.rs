//! Shared speed control for OLED and segment panels.
//!
//! The caller supplies the poll time and acquisition times. Before the ramp,
//! Sources::apply in crates/external-air/src/control.rs compares local gas,
//! particle and optional external demands in motor units. On 3H, `cycle.rs`
//! passes the requested RPM back to `apps/purifier/src/runtime/control.rs`.
//! Follow motor::request into `apps/purifier/src/motor.rs` for the interlocks and
//! `boards/purifier-boards/src/drivers/fan/gated_timer.rs` for the pulse output.
//! Cycle::step resolves source expiry and interlocks before entering this layer.
use crate::Inputs;
use link_service::CurveOutput;
use purifier_core::{
    Controller, Pm25Mean,
    curve::{CurveParams, CurveSet},
    demand_ramp, mean,
    profile::{AirSample, Rpm},
};

/// The one-minute PM2.5 mean and the fan command ramp.
#[derive(Clone)]
pub struct CurveRun {
    layer: demand_ramp::Layer,
    pub(super) mean: Pm25Mean,
    mean_next_ms: u64,
}

impl CurveRun {
    /// Start with an empty measurement history and a stopped fan.
    #[must_use]
    pub const fn new(now_ms: u64) -> Self {
        Self {
            layer: demand_ramp::Layer::new(),
            mean: Pm25Mean::new(),
            mean_next_ms: now_ms.saturating_add(mean::TICK_MS),
        }
    }

    /// The next mean or ramp tick.
    #[must_use]
    pub fn deadline(&self) -> u64 {
        self.layer
            .next_tick_ms()
            .map_or(self.mean_next_ms, |tick| self.mean_next_ms.min(tick))
    }

    /// Run one control pass. The caller supplies acquisition timestamps and fresh coarse data.
    /// The 3H retains its whole-Hz ramp and 91:30 fields. Demand always leaves in RPM.
    pub fn step(
        &mut self,
        input: Inputs,
        air: AirSample,
        ctl: &mut Controller,
        update_hold: bool,
    ) -> (Option<Rpm>, CurveOutput) {
        self.step_with_sources::<{ external_air::CAPACITY }>(input, air, ctl, update_hold, None)
    }

    /// The local sample and one-minute mean stay independent of host
    /// observations. Cooperation can raise only the input to the existing
    /// Auto layer. The same ramp, calibration and stop rules still apply.
    pub(super) fn step_with_sources<const N: usize>(
        &mut self,
        input: Inputs,
        air: AirSample,
        ctl: &mut Controller,
        update_hold: bool,
        sources: Option<&mut external_air::SourceSet<N>>,
    ) -> (Option<Rpm>, CurveOutput) {
        let now_ms = input.now_ms;
        self.update_mean(now_ms, input.pm.filter(|_| !input.pm_held));

        let set = ctl.current_set();
        let pm25_avg_x10 = self.mean.mean_x10(now_ms);
        let pm25_x10 = match set {
            Some(CurveSet::Auto) => {
                pm25_avg_x10.or_else(|| self.mean.current(now_ms).map(|pm| pm.saturating_mul(10)))
            }
            Some(CurveSet::Sleep) if ctl.curve(CurveSet::Sleep).rev != 0 => pm25_avg_x10,
            _ => None,
        };
        let resolution = ctl.rpm_per_curve_unit();
        let off = ctl.take_power_dip();
        let mut demand = demand_ramp::Inputs {
            now_ms,
            inhibit: input.supervisor.inhibits() || !input.nv_handed_over,
            off,
            update_hold,
            set,
            params: set.map_or(CurveParams::AUTO_DEFAULT, |set| ctl.curve(set).params),
            active: set
                .and_then(|set| ctl.curve_anchors(set))
                .map(|y| demand_ramp::Active {
                    x: ctl.anchor_x(),
                    y,
                }),
            pm25_x10,
            fixed: ctl
                .fixed_demand()
                .map_or(0, |rpm| rpm.get().checked_div(resolution).unwrap_or(0)),
            floor: ctl.coarse_floor(air).checked_div(resolution).unwrap_or(0),
        };
        let retired = sources.is_some_and(|sources| sources.apply(&mut demand, ctl));
        let out = self.layer.step_with_source_change(&demand, retired);
        let telemetry = CurveOutput {
            pm25_avg_x10,
            curve_target: out.curve_target,
            ramp_cmd: out.ramp_cmd,
        };
        (Rpm::new(out.demand.saturating_mul(resolution)), telemetry)
    }

    fn update_mean(&mut self, now_ms: u64, mut reading: Option<(u64, u16)>) {
        let delay = now_ms.saturating_sub(self.mean_next_ms);
        if delay >= mean::ENTRIES as u64 * mean::TICK_MS {
            self.mean = Pm25Mean::new();
        }
        // A long gap starts the schedule again from now. Avoid backdating a new frame
        // into ticks that were due before it reached the sensor mailbox.
        if delay > 10 * mean::TICK_MS {
            self.mean_next_ms = now_ms;
        }
        while now_ms >= self.mean_next_ms {
            if let Some((at_ms, value)) = reading.filter(|(at, _)| *at <= self.mean_next_ms) {
                self.mean.reading(at_ms, value);
                reading = None;
            }
            self.mean.tick(self.mean_next_ms);
            let Some(next) = self.mean_next_ms.checked_add(mean::TICK_MS) else {
                break;
            };
            self.mean_next_ms = next;
        }
        if let Some((at_ms, value)) = reading {
            self.mean.reading(at_ms, value);
        }
    }
}
