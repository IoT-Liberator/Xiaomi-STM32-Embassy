//! Feeds the one-minute mean of PM2.5 and asks the curve for the speed.
use crate::Inputs;
use link_service::{CurveOutput, HostLink};
use purifier_core::{Controller, Pm25Mean, curve, demand_ramp, mean};

/// The one-minute mean and the curve, for both kinds of fan.
pub(super) struct CurveRun {
    pub(super) layer: demand_ramp::Layer,
    pub(super) mean: Pm25Mean,
    pub(super) mean_next_ms: u64,
}

impl CurveRun {
    pub(super) const fn new(now_ms: u64) -> Self {
        Self {
            layer: demand_ramp::Layer::new(),
            mean: Pm25Mean::new(),
            mean_next_ms: now_ms.saturating_add(mean::TICK_MS),
        }
    }

    /// RPM enters and leaves the layer. The 3H retains its whole-Hz ramp and 91:30 fields.
    pub(super) fn step(
        &mut self,
        input: Inputs,
        ctl: &mut Controller,
        link: &HostLink,
        stepped: u16,
        floor: u16,
    ) -> (u16, CurveOutput) {
        let now_ms = input.now_ms;
        if let Some((at_ms, value)) = input.pm {
            self.mean.reading(at_ms, value);
        }
        // One mean entry per second; a long gap starts the schedule again from now.
        if now_ms.saturating_sub(self.mean_next_ms) > 10 * mean::TICK_MS {
            self.mean_next_ms = now_ms;
        }
        while now_ms >= self.mean_next_ms {
            self.mean.tick(self.mean_next_ms);
            self.mean_next_ms = self.mean_next_ms.saturating_add(mean::TICK_MS);
        }
        let set = ctl.current_set();
        let pm25_avg_x10 = self.mean.mean_x10(now_ms);
        let resolution = ctl.rpm_per_curve_unit();
        let out = self.layer.step(&demand_ramp::Inputs {
            now_ms,
            // Row 1, including a condition that came and went since the previous pass.
            inhibit: input.supervisor.inhibits(),
            off: ctl.take_power_dip(),
            update_hold: link.update_hold(),
            set,
            params: set.map_or(curve::CurveParams::AUTO_DEFAULT, |s| ctl.curve(s).params),
            active: ctl
                .anchor_y()
                .filter(|_| ctl.curve_active())
                .map(|y| demand_ramp::Active {
                    x: ctl.anchor_x(),
                    y,
                    auto_no_reading: ctl.auto_no_reading().unwrap_or(0),
                }),
            mean_x10: pm25_avg_x10,
            stepped: stepped / resolution,
            floor: if set == Some(curve::CurveSet::Auto) {
                floor / resolution
            } else {
                0
            },
        });
        let telemetry = CurveOutput {
            pm25_avg_x10,
            curve_target: out.curve_target,
            ramp_cmd: out.ramp_cmd,
        };
        (out.demand.saturating_mul(resolution), telemetry)
    }
}
