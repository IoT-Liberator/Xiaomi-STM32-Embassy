//! Auto compares demands in RPM. Each external
//! channel uses a last-valid-sample filter bounded by its own sequence and
//! remaining lifetime. No mean can carry a revoked room into the next sweep.
//! The existing one-minute PM2.5 filter runs only on the local UART stream.
//! Selection occurs before the common dead band, ramp and motor supervisor.

use crate::{Channel, LOCAL, SourceSet, gas};
use purifier_core::{
    Controller, CurveSet, curve,
    demand_ramp::{Inputs, Layer},
    profile::AirSample,
};

/// Air inputs after the caller applies any changes in source eligibility.
pub struct AirControl<'a, const N: usize> {
    /// A firmware update or other maintenance operation holds the motor stopped.
    pub update_hold: bool,
    /// Previously eligible observations were retired before this pass.
    pub sources_retired: bool,
    /// Independently timed local and optional external measurements.
    pub sources: Option<&'a mut SourceSet<N>>,
}

/// Attribution of the largest eligible request, independent of which
/// producer supplies the large PM2.5 digits.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Demand {
    /// Opaque source ID or zero for local.
    pub id: u16,
    /// Quantity responsible for the request.
    pub channel: Channel,
    /// Capped request before the dead band and ramp, in RPM.
    pub rpm: u16,
    /// Maximum RPM allowed by the local curve.
    pub ceiling_rpm: u16,
    /// The local gas estimator won independently of the ppb channel.
    pub from_index: bool,
}

impl<const N: usize> SourceSet<N> {
    /// Add eligible external demands to the existing control input. The
    /// caller passes the returned source-change flag to
    /// [`Layer::step_with_source_change`]. A retired source must not hold
    /// the target inside the dead band. Local measurements stay independent.
    pub fn apply(&mut self, inputs: &mut Inputs, ctl: &Controller) -> bool {
        let previous = self.dominant.take();
        let revoked = core::mem::take(&mut self.revoked);
        if inputs.set != Some(CurveSet::Auto) || !Layer::row(inputs).curve() {
            return revoked;
        }
        let Some(active) = inputs.active else {
            return revoked;
        };
        let Some(x) = inputs.params.shifted(active.x) else {
            return revoked;
        };
        let cap = curve::cap_speed(active.y, inputs.params.cap);
        let now = inputs.now_ms;
        let index = self.index(now).filter(|_| self.gas_filter);
        let ppb = self.native_ppb(now).filter(|_| self.gas_filter);
        if !self.enabled && index.is_none() && ppb.is_none() {
            return revoked || previous.is_some_and(|d| d.channel == Channel::Tvoc);
        }
        self.remember_winners(now);
        let mut winner = None;
        let mut consider = |id: u16, channel: Channel, speed: u16, from_index: bool| {
            let rpm = speed.min(cap);
            let same = previous
                .is_some_and(|d| d.id == id && d.channel == channel && d.from_index == from_index);
            if winner.is_none_or(|d: Demand| d.rpm < rpm || (d.rpm == rpm && same)) {
                winner = Some(Demand {
                    id,
                    channel,
                    rpm,
                    ceiling_rpm: cap,
                    from_index,
                });
            }
        };

        // Compare requests in priority order, retaining the incumbent on ties.
        // On a plateau the highest concentration may come from another slot.
        let local_pm = inputs.pm25_x10;
        let ids = core::iter::once(LOCAL).chain(
            self.external
                .iter()
                .filter(|s| self.enabled && s.id != LOCAL)
                .map(|s| s.id),
        );
        for id in ids {
            let value = |channel| self.reading(id, channel, now).valid().map(|v| v as u16);
            let fine = if id == LOCAL {
                local_pm // Local one-minute mean, already in tenths.
            } else {
                value(Channel::Pm25).map(|v| v.saturating_mul(10))
            };
            if let Some(pm) = fine {
                inputs.pm25_x10 = inputs.pm25_x10.max(fine);
                consider(
                    id,
                    Channel::Pm25,
                    active.response.rpm(x, active.y, inputs.params, pm),
                    false,
                );
            }
            if let Some(coarse) = value(Channel::Coarse) {
                let sample = AirSample {
                    pm25: None,
                    coarse: Some(coarse),
                };
                let floor = ctl.coarse_floor(sample).min(cap);
                inputs.floor = inputs.floor.max(floor);
                consider(id, Channel::Coarse, floor, false);
            }
            if self.gas_filter {
                let mut gas_floor = |request: u16, from_index| {
                    let request = request.min(cap);
                    if request > active.y[0] {
                        consider(id, Channel::Tvoc, request, from_index);
                        inputs.floor = inputs.floor.max(request);
                    }
                };
                if let Some(v) = value(Channel::Tvoc) {
                    gas_floor(gas::ppb_request(v, active.y), false);
                }
                if let Some(v) = index.filter(|_| id == LOCAL) {
                    gas_floor(gas::index_request(v, active.y), true);
                }
            }
        }
        self.dominant = winner;
        revoked
            || previous.is_some_and(|old| {
                (old.id != LOCAL || old.channel == Channel::Tvoc)
                    && winner.is_none_or(|new| {
                        old.id != new.id
                            || old.channel != new.channel
                            || old.from_index != new.from_index
                    })
            })
    }
}
