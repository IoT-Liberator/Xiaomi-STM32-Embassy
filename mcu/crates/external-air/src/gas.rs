//! Local VOC observations and the two independent gas response curves.
//! Only native ppb readings share the external concentration channel.
//! The estimated equivalent is telemetry only. It never feeds Auto.
use crate::{Channel, LOCAL, Sample, SourceSet, Value};
use purifier_core::{
    curve::{self, ANCHORS, CurveParams},
    freshness::TH_STALE_MS,
};

const INDEX: [i16; ANCHORS] = [150, 200, 250, 300, 350, 400];
const PPB: [u16; ANCHORS] = [250, 500, 750, 1000, 1500, 2000];

fn request(x: [i16; ANCHORS], y: [u16; ANCHORS], value: u16) -> u16 {
    // The PM interpolator expects inputs at or above the first anchor.
    let bounded = value.max(x[0] as u16);
    curve::command(x, y, CurveParams::AUTO_DEFAULT, bounded.saturating_mul(10))
}

pub(crate) fn ppb_request(ppb: u16, speeds: [u16; ANCHORS]) -> u16 {
    request(PPB.map(|v| v as i16), speeds, ppb)
}

pub(crate) fn index_request(index: u16, speeds: [u16; ANCHORS]) -> u16 {
    request(INDEX, speeds, index)
}

impl<const N: usize> SourceSet<N> {
    /// Whether TVOC contributes to Auto. This is a declared filter property,
    /// independent of the RFID record, current measurements and participation.
    #[must_use]
    pub const fn has_activated_carbon(&self) -> bool {
        self.gas_filter
    }

    /// An activated-carbon filter is the default configuration. A host may
    /// override it for a replacement filter independently of tag availability.
    pub fn set_gas_filter(&mut self, present: bool) {
        self.gas_filter = present;
        if !present && self.dominant.is_some_and(|d| d.channel == Channel::Tvoc) {
            self.dominant = None;
            self.revoked = true;
        }
    }

    /// The climate task provides a new sample or explicit unavailability.
    pub fn local_gas(&mut self, index: Option<u16>, ppb: Option<u16>, acquired_ms: u64) {
        let ttl = TH_STALE_MS.get();
        self.local(Channel::Tvoc, ppb.map(i32::from), acquired_ms, ttl);
        self.voc_index = index.filter(|&v| v <= 500).map_or(Sample::EMPTY, |v| {
            Sample::from_value(acquired_ms, Value::Valid(i32::from(v)), 0, 0, ttl)
        });
    }

    /// Fresh local unitless VOC index.
    #[must_use]
    pub fn index(&self, now: u64) -> Option<u16> {
        self.voc_index
            .at(now)
            .valid()
            .and_then(|v| u16::try_from(v).ok())
    }

    /// Native local sensor output only, independent of binding participation.
    #[must_use]
    pub fn native_ppb(&self, now: u64) -> Option<u16> {
        self.reading(LOCAL, Channel::Tvoc, now)
            .valid()
            .and_then(|v| u16::try_from(v).ok())
    }

    /// Approximate ppb equivalent of the local response, available only
    /// without native ppb. Below the first anchor interpolate from zero.
    /// The top anchor saturates. This is not a calibrated gas measurement.
    #[must_use]
    pub fn estimated_ppb(&self, now: u64) -> Option<u16> {
        if self.native_ppb(now).is_some() {
            return None;
        }
        let index = self.index(now)?;
        let start = INDEX[0] as u32;
        Some(if u32::from(index) < start {
            ((u32::from(index) * u32::from(PPB[0]) + start / 2) / start) as u16
        } else {
            index_request(index, PPB)
        })
    }
}
