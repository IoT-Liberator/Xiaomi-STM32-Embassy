//! Local air measurements and optional observations from other producers.
//! Without external observations, `gas.rs` still supplies local VOC index and native ppb
//! requests to `control.rs`. Only the local index can supply an estimate.
//!
//! [`Sources::reading`] always addresses one producer. [`Sources::effective`]
//! is the internal maximum for a single pollutant. Neither is written back
//! to local sensor telemetry. `source.rs` validates batches and paired masses,
//! `control.rs` compares Auto requests using the receiving motor's calibration.
//! `reading.rs` defines channel units, sequence acceptance and expiry.
#![no_std]
#![forbid(unsafe_code)]

mod control;
mod gas;
mod reading;
mod source;

pub use control::{AirControl, Demand};
use reading::Sample;
pub use reading::{CHANNELS, Channel, Error, MAX_MS, Observation, Reading, State, Value};
use source::Source;

/// External producer slots in addition to the local sensor.
pub const CAPACITY: usize = 8;
/// Maximum UTF-8 bytes in a complete label.
pub const NAME_BYTES: usize = 24;
/// Identifier reserved for measurements made by this purifier.
pub const LOCAL: u16 = 0;

/// One presentation request consumed by a panel already allowed to show it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Show {
    /// Compare the sources by channel.
    All,
    /// Walk through each producer's details.
    Details,
    /// Inspect a particular producer, including local.
    One(u16),
    /// Restore the normal screen.
    Cancel,
}

/// A channel maximum in the original measurement units.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Winner {
    /// Session-local opaque identifier. Zero means local.
    pub id: u16,
    /// A valid measurement, including zero.
    pub value: i32,
}

/// Full capacity on controllers with an OLED.
pub type Sources = SourceSet<CAPACITY>;

/// Cooperative state for one consumer. The caller owns authorization, session
/// ordering and mapping of opaque IDs. No source label acts as an identity.
pub struct SourceSet<const SLOTS: usize> {
    local: [Sample; CHANNELS + 1],
    external: [Source; SLOTS],
    preferred: [u16; CHANNELS + 1],
    generation: u32,
    enabled: bool,
    dominant: Option<Demand>,
    revoked: bool,
    voc_index: Sample,
    gas_filter: bool,
    /// Pending request. Removing an inspected source cancels its presentation.
    pub pending_show: Option<Show>,
}

impl<const N: usize> Default for SourceSet<N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const SLOTS: usize> SourceSet<SLOTS> {
    /// Local-only operation until the host explicitly enables cooperation.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            local: [Sample::EMPTY; CHANNELS + 1],
            external: [Source::EMPTY; SLOTS],
            preferred: [LOCAL; CHANNELS + 1],
            generation: 0,
            enabled: false,
            dominant: None,
            revoked: false,
            voc_index: Sample::EMPTY,
            gas_filter: true,
            pending_show: None,
        }
    }

    /// Discard every measurement. A new boot must not replay old maxima.
    pub fn reset(&mut self) {
        self.clear_external();
        self.local.fill(Sample::EMPTY);
        self.voc_index = Sample::EMPTY;
        self.gas_filter = true;
    }

    /// On loss of the radio session, retain only the local acquisition clocks.
    pub fn clear_external(&mut self) {
        self.external.fill(Source::EMPTY);
        self.set_enabled(false);
    }

    /// Set participation in Auto. Inspection remains separate from participation.
    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
        if !enabled {
            self.revoke_demand();
            self.pending_show = Some(Show::Cancel);
            self.preferred.fill(LOCAL);
        }
    }

    fn revoke_demand(&mut self) {
        self.revoked |= self
            .dominant
            .take()
            .is_some_and(|d| d.id != LOCAL || d.channel == Channel::Tvoc);
    }

    /// Whether participation was explicitly enabled for this session.
    #[must_use]
    pub const fn enabled(&self) -> bool {
        self.enabled
    }

    /// Earliest channel expiration strictly after now, or u64::MAX.
    #[must_use]
    pub fn deadline(&self, now_ms: u64) -> u64 {
        let mut next = u64::MAX;
        let mut visit = |channels: &[Sample]| {
            for sample in channels {
                let t = sample.deadline();
                if t > now_ms && t < next {
                    next = t;
                }
            }
        };
        for source in &self.external {
            if source.id != 0 {
                visit(&source.samples);
            }
        }
        visit(&self.local);
        visit(core::slice::from_ref(&self.voc_index));
        next
    }

    /// Record a local channel with its true acquisition time. The caller
    /// clears unsupported channels on a sensor change. No compatibility
    /// field qualifies as a measured mass without separate evidence.
    pub fn local(
        &mut self,
        channel: Channel,
        value: Option<i32>,
        acquired_ms: u64,
        lifetime_ms: u32,
    ) {
        let sample = &mut self.local[channel as usize];
        *sample = match value {
            Some(v) if channel.accepts(v) => {
                Sample::from_value(acquired_ms, Value::Valid(v), 0, 0, lifetime_ms)
            }
            _ => Sample::EMPTY,
        };
    }

    /// Add a producer or update its metadata atomically. A rename preserves
    /// the generation, acquisition clocks and per-channel sequence history.
    pub fn register(&mut self, id: u16, name: &str, capabilities: u8) -> Result<(), Error> {
        if id == LOCAL {
            return Err(Error::Id);
        }
        if name.len() > NAME_BYTES || name.chars().any(char::is_control) {
            return Err(Error::Name);
        }
        if capabilities == 0 || capabilities >> CHANNELS != 0 {
            return Err(Error::Channel);
        }
        let index = self
            .external
            .iter()
            .position(|s| s.id == id)
            .or_else(|| self.external.iter().position(|s| s.id == LOCAL))
            .ok_or(Error::Capacity)?;
        let slot = &mut self.external[index];
        if slot.id != id {
            self.generation = self.generation.wrapping_add(1).max(1);
            slot.id = id;
            slot.generation = self.generation;
        }
        let changed = slot.capabilities != capabilities;
        slot.update(name, capabilities);
        if changed && self.dominant.is_some_and(|d| d.id == id) {
            self.revoke_demand();
        }
        Ok(())
    }

    /// Revoke a producer immediately, with no inheritance on slot reuse.
    pub fn remove(&mut self, id: u16) -> bool {
        if id == LOCAL {
            return false;
        }
        let Some(slot) = self.external.iter_mut().find(|s| s.id == id) else {
            return false;
        };
        *slot = Source::EMPTY;
        for previous in &mut self.preferred {
            if *previous == id {
                *previous = LOCAL;
            }
        }
        if self.dominant.is_some_and(|d| d.id == id) {
            self.revoke_demand();
        }
        self.pending_show = Some(Show::Cancel);
        true
    }

    /// Apply one observation. A replay, error or partial
    /// duplicate cannot change the producer or refresh any clock.
    pub fn observe(&mut self, now_ms: u64, observation: Observation) -> Result<(), Error> {
        let id = observation.id;
        self.external
            .iter_mut()
            .find(|s| id != LOCAL && s.id == id)
            .ok_or(Error::Id)?
            .observe(now_ms, observation)?;
        self.remember_winners(now_ms);
        Ok(())
    }

    fn source(&self, id: u16) -> Option<&Source> {
        self.external.iter().find(|s| id != LOCAL && s.id == id)
    }

    /// Stable external slot, indexed from zero. Vacancies stay vacant until reuse.
    #[must_use]
    pub fn slot(&self, index: usize) -> Option<u16> {
        self.external
            .get(index)
            .map(|s| s.id)
            .filter(|&id| id != LOCAL)
    }

    /// A new instance receives a new generation even if the host reuses its ID.
    #[must_use]
    pub fn generation(&self, id: u16) -> Option<u32> {
        if id == LOCAL {
            Some(0)
        } else {
            self.source(id).map(|s| s.generation)
        }
    }

    /// Complete UTF-8 label, possibly empty.
    #[must_use]
    pub fn name(&self, id: u16) -> Option<&str> {
        if id == LOCAL {
            Some("Local")
        } else {
            self.source(id)?.name()
        }
    }

    /// Report mask, excluding the computed index.
    #[must_use]
    pub fn capabilities(&self, id: u16) -> Option<u8> {
        if id == LOCAL {
            return Some(Channel::INPUTS.iter().fold(0, |mask, &c| {
                if self.local[c as usize].data.state == State::Missing {
                    mask
                } else {
                    mask | c.mask()
                }
            }));
        }
        self.source(id).map(|s| s.capabilities)
    }

    /// Read one producer, including local. This never renews its observation.
    #[must_use]
    pub fn reading(&self, id: u16, channel: Channel, now_ms: u64) -> Reading {
        if id == LOCAL {
            return self.local[channel as usize].at(now_ms);
        }
        self.source(id)
            .map_or(Reading::MISSING, |s| s.read(channel, now_ms))
    }

    /// The last eligible Auto request before the motor ramp, in RPM.
    #[must_use]
    pub const fn dominant(&self) -> Option<Demand> {
        self.dominant
    }

    /// A UART read can cross an external deadline after the last control pass.
    /// Only control can select a replacement or retire its filtered local demand.
    #[must_use]
    pub fn dominant_at(&self, now_ms: u64) -> Option<Demand> {
        self.dominant.filter(|d| {
            if d.from_index {
                self.index(now_ms).is_some()
            } else if d.id == LOCAL && d.channel == Channel::Pm25 {
                true // The local PM mean has a separate acquisition clock.
            } else {
                self.reading(d.id, d.channel, now_ms).state == State::Valid
            }
        })
    }

    /// Maximum of the current readings in a common unit. Keep the last
    /// winner on ties, otherwise prefer local and then ascending slot order.
    /// Temperature and humidity are detail fields only.
    #[must_use]
    pub fn effective(&self, channel: Channel, now_ms: u64) -> Option<Winner> {
        if matches!(channel, Channel::Temperature | Channel::Humidity) {
            return None;
        }
        let local = self.reading(LOCAL, channel, now_ms).valid();
        self.maximum(channel, now_ms, local)
    }

    fn maximum(&self, channel: Channel, now_ms: u64, local: Option<i32>) -> Option<Winner> {
        let mut winner = local.map(|value| Winner { id: LOCAL, value });
        if self.enabled {
            for source in self.external.iter().filter(|s| s.id != LOCAL) {
                let Some(value) = source.read(channel, now_ms).valid() else {
                    continue;
                };
                if winner.is_none_or(|old| {
                    value > old.value
                        || (value == old.value && self.preferred[channel as usize] == source.id)
                }) {
                    winner = Some(Winner {
                        id: source.id,
                        value,
                    });
                }
            }
        }
        winner
    }

    fn remember_winners(&mut self, now_ms: u64) {
        if self.enabled {
            for channel in Channel::POLLUTANTS {
                self.preferred[channel as usize] =
                    self.effective(channel, now_ms).map_or(LOCAL, |w| w.id);
            }
        }
    }
}
