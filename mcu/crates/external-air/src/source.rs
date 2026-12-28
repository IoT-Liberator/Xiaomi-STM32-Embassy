//! One external producer. Updating one mass channel invalidates any earlier
//! pair. Matching sequence numbers from two separate writes never form a pair.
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
    paired: bool,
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
        paired: false,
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
                if matches!(channel, Channel::Pm25 | Channel::Pm10) {
                    self.paired = false;
                }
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
        if !self.paired {
            return Reading::MISSING;
        }
        let fine = self.samples[Channel::Pm25 as usize].at(now_ms);
        let total = self.samples[Channel::Pm10 as usize].at(now_ms);
        // Both components came from the same observation and share its clock.
        let value = if fine.state == State::Valid {
            i32::from(CoarseIndex::from_pair(fine.value as u16, total.value as u16).get())
        } else {
            0
        };
        Reading { value, ..fine }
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
        let pair = (
            values[Channel::Pm25 as usize],
            values[Channel::Pm10 as usize],
        );
        self.paired = match pair {
            (None, None) => self.paired,
            (Some(Value::Valid(_)), Some(Value::Valid(_))) => true,
            _ => false,
        };
        Ok(())
    }
}
