//! One producer with independently expiring channels. Derive coarse only
//! while both same-source mass readings are valid.
use crate::{
    CHANNELS, Channel, Error, MAX_MS, NAME_BYTES, Observation, Reading, State, Value,
    reading::Sample,
};
use drv_pms::CoarseIndex;

#[derive(Clone, Copy)]
pub(crate) struct Source {
    pub(crate) id: u16,
    pub(crate) generation: u32,
    pub(crate) capabilities: u8,
    name: [u8; NAME_BYTES],
    length: u8,
    /// Channels with a sequence to check, even while the capability is absent.
    seen: u8,
    pub(crate) samples: [Sample; CHANNELS],
}

impl Source {
    pub(crate) const EMPTY: Self = Self {
        id: 0,
        generation: 0,
        capabilities: 0,
        name: [0; NAME_BYTES],
        length: 0,
        seen: 0,
        samples: [Sample::EMPTY; CHANNELS],
    };

    pub(crate) fn update(&mut self, name: &str, capabilities: u8) {
        self.length = name.len() as u8;
        self.name.fill(0);
        self.name[..name.len()].copy_from_slice(name.as_bytes());
        self.capabilities = capabilities;
        for channel in Channel::INPUTS {
            if capabilities & channel.mask() == 0 {
                let sample = &mut self.samples[channel as usize];
                let seq = sample.data.seq;
                *sample = Sample::EMPTY;
                sample.data.seq = seq;
            }
        }
    }

    pub(crate) fn name(&self) -> Option<&str> {
        core::str::from_utf8(self.name.get(..usize::from(self.length))?).ok()
    }

    pub(crate) fn read(&self, channel: Channel, now_ms: u64) -> Reading {
        if channel != Channel::Coarse {
            return self.samples[channel as usize].at(now_ms);
        }
        let fine = self.samples[Channel::Pm25 as usize].at(now_ms);
        let total = self.samples[Channel::Pm10 as usize].at(now_ms);
        for component in [fine, total] {
            if component.state != State::Valid {
                return Reading {
                    value: 0,
                    ..component
                };
            }
        }
        // The derived value uses the older age and expires with the first
        // component. Its sequence identifies the fine channel only.
        Reading {
            value: i32::from(CoarseIndex::from_pair(fine.value as u16, total.value as u16).get()),
            age_ms: fine.age_ms.max(total.age_ms),
            remaining_ms: fine.remaining_ms.min(total.remaining_ms),
            ..fine
        }
    }

    pub(crate) fn observe(&mut self, now_ms: u64, observation: Observation) -> Result<(), Error> {
        let Observation {
            seq,
            age_ms,
            remaining_ms,
            values,
            ..
        } = observation;
        if !(1..=MAX_MS).contains(&remaining_ms) || age_ms > MAX_MS {
            return Err(Error::Range);
        }
        // Reject the whole batch before writing any channel. A partial replay
        // must never rejoin two unrelated measurements in the pairing state.
        let mut added = 0;
        let mut repeated = false;
        for (channel, entry) in Channel::INPUTS.into_iter().zip(values) {
            let Some(value) = entry else { continue };
            if self.capabilities & channel.mask() == 0 {
                return Err(Error::Channel);
            }
            if let Value::Valid(v) = value
                && !channel.accepts(v)
            {
                return Err(Error::Range);
            }
            if self.seen & channel.mask() == 0 {
                added |= channel.mask();
                continue;
            }
            match self.samples[channel as usize].validate(&Sample::from_value(
                now_ms,
                value,
                seq,
                age_ms,
                remaining_ms,
            )) {
                Ok(()) => added |= channel.mask(),
                Err(Error::Duplicate) => repeated = true,
                Err(error) => return Err(error),
            }
        }
        if repeated {
            return Err(if added != 0 {
                Error::Stale
            } else {
                Error::Duplicate
            });
        }
        if added == 0 {
            return Err(Error::Channel);
        }
        self.seen |= added;
        for (sample, value) in self.samples.iter_mut().zip(values) {
            if let Some(value) = value {
                *sample = Sample::from_value(now_ms, value, seq, age_ms, remaining_ms);
            }
        }
        Ok(())
    }
}
