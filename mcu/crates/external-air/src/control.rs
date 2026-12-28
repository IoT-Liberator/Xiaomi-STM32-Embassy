//! Auto compares demands in the receiving controller's units. Each external
//! channel uses a last-valid-sample filter bounded by its own sequence and
//! remaining lifetime. No mean can carry a revoked room into the next sweep.
//! The existing one-minute PM2.5 filter runs only on the local UART stream.
//! Selection occurs before the common dead band, ramp and motor supervisor.

use crate::{Channel, Error, LOCAL, Sources};
use purifier_core::{
    Controller, CurveSet,
    curve::{self, ANCHORS, CurveParams},
    demand_ramp::{Inputs, Layer},
    profile::AirSample,
};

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
}

/// Optional mapping from channel-specific concentrations to the six
/// calibrated Auto speeds. No alternate mapping is installed at boot.
/// The first anchor is zero. Anchor units match the selected channel.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Policy {
    /// PM1, PM10 or TVOC concentration steps for this channel.
    pub anchors: [u16; ANCHORS],
}

const OPTIONAL: [Channel; 3] = [Channel::Pm1, Channel::Pm10, Channel::Tvoc];

impl Sources {
    /// Install or clear a qualified channel-specific curve. This API is
    /// firmware configuration only. No observation can set motor speeds.
    pub fn set_policy(&mut self, channel: Channel, policy: Option<Policy>) -> Result<(), Error> {
        let index = OPTIONAL
            .iter()
            .position(|&c| c == channel)
            .ok_or(Error::Channel)?;
        if let Some(policy) = policy {
            // The curve primitive accepts a u16 input in tenths of a unit.
            if policy.anchors[0] != 0
                || policy.anchors[ANCHORS - 1] > u16::MAX / 10
                || policy.anchors.windows(2).any(|p| p[0] >= p[1])
            {
                return Err(Error::Range);
            }
        }
        self.policies[index] = policy;
        Ok(())
    }

    /// Add eligible external demands to the existing control input. The
    /// caller passes the returned source-change flag to
    /// [`Layer::step_with_source_change`]. A retired source must not hold
    /// the target inside the dead band. Local measurements stay independent.
    pub fn apply(&mut self, inputs: &mut Inputs, ctl: &Controller) -> bool {
        let previous = self.dominant.take();
        let revoked = core::mem::take(&mut self.revoked);
        if !self.enabled || inputs.set != Some(CurveSet::Auto) || !Layer::row(inputs).curve() {
            return revoked;
        }
        let Some(active) = inputs.active else {
            return revoked;
        };
        let Some(x) = inputs.params.shifted(active.x) else {
            return revoked;
        };
        let cap = curve::cap_speed(active.y, inputs.params.cap);
        let unit = ctl.rpm_per_curve_unit();
        let now = inputs.now_ms;
        self.remember_winners(now);
        let mut winner = None;
        let mut consider = |id: u16, channel: Channel, speed: u16| {
            let rpm = speed.min(cap).saturating_mul(unit);
            let same = previous.is_some_and(|d| d.id == id && d.channel == channel);
            if winner.is_none_or(|d: Demand| d.rpm < rpm || (d.rpm == rpm && same)) {
                winner = Some(Demand {
                    id,
                    channel,
                    rpm,
                    ceiling_rpm: cap.saturating_mul(unit),
                });
            }
        };

        // A larger concentration does not necessarily request more RPM.
        // On a speed plateau or at a cap, keep the current eligible producer.
        let mut compare = |channel, local: Option<u16>, command: &dyn Fn(u16) -> u16| {
            let input = |v: i32| {
                if channel == Channel::Pm25 {
                    (v as u16).saturating_mul(10)
                } else {
                    v as u16
                }
            };
            let remote = self.maximum(channel, now, None);
            let peak = local.max(remote.map(|w| input(w.value)))?;
            let speed = command(peak).min(cap);
            let mut id = remote
                .filter(|w| input(w.value) == peak)
                .map_or(LOCAL, |w| w.id);
            if id != LOCAL && local.is_some_and(|v| command(v).min(cap) == speed) {
                id = LOCAL;
            }
            if let Some(old) = previous.filter(|d| d.channel == channel && d.id != id) {
                let prior = if old.id == LOCAL {
                    local
                } else {
                    self.reading(old.id, channel, now).valid().map(input)
                };
                if prior.is_some_and(|v| command(v).min(cap) == speed) {
                    id = old.id;
                }
            }
            consider(id, channel, speed);
            Some((peak, speed))
        };
        // Apply the local Auto curve to the largest filtered PM2.5. Local
        // samples enter in tenths after the one-minute filter.
        if let Some((fine, _)) = compare(Channel::Pm25, inputs.pm25_x10, &|pm| {
            curve::command(x, active.y, inputs.params, pm)
        }) {
            inputs.pm25_x10 = Some(fine);
        }
        let local = |channel| self.reading(LOCAL, channel, now).valid().map(|v| v as u16);
        if let Some((_, floor)) = compare(Channel::Coarse, local(Channel::Coarse), &|index| {
            let sample = AirSample {
                pm25: None,
                coarse: Some(index),
            };
            ctl.coarse_floor(sample).checked_div(unit).unwrap_or(0)
        }) {
            inputs.floor = inputs.floor.max(floor);
        }
        for (channel, policy) in OPTIONAL.into_iter().zip(self.policies) {
            let Some(policy) = policy else { continue };
            let anchors = policy.anchors.map(|v| v as i16);
            if let Some((_, request)) = compare(channel, local(channel), &|value| {
                curve::command(
                    anchors,
                    active.y,
                    CurveParams::AUTO_DEFAULT,
                    value.saturating_mul(10),
                )
            }) {
                inputs.floor = inputs.floor.max(request);
            }
        }
        self.dominant = winner;
        revoked
            || previous.is_some_and(|old| {
                old.id != LOCAL
                    && winner.is_none_or(|new| old.id != new.id || old.channel != new.channel)
            })
    }
}
