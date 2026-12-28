//! Each channel has an independent observation clock. An accepted value
//! supersedes its predecessor, so stale history cannot reappear at expiry.

/// Maximum age or remaining lifetime represented by the host protocol.
pub const MAX_MS: u32 = 3_600_000;
/// Number of transport channels. The seventh channel is computed locally.
pub const CHANNELS: usize = 6;

/// Positions in a report mask. The MCU never accepts a remote coarse index.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum Channel {
    /// PM2.5 in µg/m³.
    Pm25,
    /// PM1.0 in µg/m³.
    Pm1,
    /// PM10 in µg/m³.
    Pm10,
    /// Total volatile organic compounds in ppb.
    Tvoc,
    /// Temperature in tenths of a degree Celsius.
    Temperature,
    /// Relative humidity in tenths of a percent.
    Humidity,
    /// Unitless index derived from one qualified pair or a local H44 frame.
    Coarse,
}

impl Channel {
    /// All input channels, in wire order.
    pub const INPUTS: [Self; CHANNELS] = [
        Self::Pm25,
        Self::Pm1,
        Self::Pm10,
        Self::Tvoc,
        Self::Temperature,
        Self::Humidity,
    ];
    /// Pollutants for which the controller can select a common-unit maximum.
    pub const POLLUTANTS: [Self; 5] = [Self::Pm25, Self::Pm1, Self::Pm10, Self::Tvoc, Self::Coarse];

    /// One bit per value in a host observation. The index has no wire bit.
    #[must_use]
    pub const fn mask(self) -> u8 {
        if matches!(self, Self::Coarse) {
            0
        } else {
            1 << (self as u8)
        }
    }

    pub(crate) fn accepts(self, value: i32) -> bool {
        match self {
            Self::Humidity => (0..=1000).contains(&value),
            Self::Temperature => i16::try_from(value).is_ok(),
            Self::Coarse => (1..=100).contains(&value),
            _ => u16::try_from(value).is_ok(),
        }
    }
}

/// A missing field in a partial update leaves the original clock running.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Value {
    /// In the channel's documented units. Zero is a measurement.
    Valid(i32),
    /// The producer explicitly has no current measurement.
    Null,
    /// The producer reported a faulty or unusable measurement.
    Invalid,
}

/// A partial or complete set of simultaneous readings from one sensor.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Observation {
    /// Session-local identifier assigned by the authorized host.
    pub id: u16,
    /// The same sequence applies to each updated channel.
    pub seq: u16,
    /// Age at reception, including transport and queue delay.
    pub age_ms: u32,
    /// Remaining validity at reception. Zero is rejected.
    pub remaining_ms: u32,
    /// Entries in the order of [`Channel::INPUTS`].
    pub values: [Option<Value>; CHANNELS],
}

/// Reason a source change could not be applied.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    /// Reserved or unknown source identifier.
    Id,
    /// The label does not fit or contains a control character.
    Name,
    /// All external slots are in use.
    Capacity,
    /// Unsupported channel or empty selection.
    Channel,
    /// A time, measurement or configured anchor is out of range.
    Range,
    /// An older, conflicting or ambiguous sequence.
    Stale,
    /// The same observation was already applied.
    Duplicate,
}

/// A nonvalid reading never contributes its numeric field.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum State {
    /// No observation on this channel.
    Missing,
    /// Numeric value still within its lifetime.
    Valid,
    /// Explicit absence from the host.
    Null,
    /// Sensor or data error from the host.
    Invalid,
    /// Its remaining lifetime has elapsed.
    Expired,
}

/// Snapshot at the requested MCU time, without changing acquisition time.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Reading {
    /// Whether a value is usable.
    pub state: State,
    /// Meaningful only for [`State::Valid`].
    pub value: i32,
    /// Age including transport delay, saturating at u32::MAX.
    pub age_ms: u32,
    /// Time left until expiration, in milliseconds.
    pub remaining_ms: u32,
    /// Last sequence accepted for this channel.
    pub seq: u16,
}

impl Reading {
    /// No measurement has arrived.
    pub const MISSING: Self = Self {
        state: State::Missing,
        value: 0,
        age_ms: 0,
        remaining_ms: 0,
        seq: 0,
    };

    /// A missing or stale value stays distinct from a measured zero.
    #[must_use]
    pub fn valid(self) -> Option<i32> {
        (self.state == State::Valid).then_some(self.value)
    }
}

/// Store the original age separately because a source can predate our boot.
#[derive(Clone, Copy)]
pub(crate) struct Sample {
    pub(crate) received_ms: u64,
    pub(crate) data: Reading,
}

impl Sample {
    pub(crate) const EMPTY: Self = Self {
        received_ms: 0,
        data: Reading::MISSING,
    };

    pub(crate) fn from_value(
        now_ms: u64,
        value: Value,
        seq: u16,
        age_ms: u32,
        remaining_ms: u32,
    ) -> Self {
        let (state, value) = match value {
            Value::Null => (State::Null, 0),
            Value::Invalid => (State::Invalid, 0),
            Value::Valid(value) => (State::Valid, value),
        };
        Self {
            received_ms: now_ms,
            data: Reading {
                state,
                value,
                age_ms,
                remaining_ms,
                seq,
            },
        }
    }

    pub(crate) fn at(self, now_ms: u64) -> Reading {
        if self.data.state == State::Missing {
            return Reading::MISSING;
        }
        let elapsed = u32::try_from(now_ms.saturating_sub(self.received_ms)).unwrap_or(u32::MAX);
        let mut reading = self.data;
        reading.remaining_ms = reading.remaining_ms.saturating_sub(elapsed);
        reading.age_ms = reading.age_ms.saturating_add(elapsed);
        if reading.remaining_ms == 0 {
            reading.state = State::Expired;
            reading.value = 0;
        }
        reading
    }

    pub(crate) fn deadline(self) -> u64 {
        self.received_ms
            .saturating_add(u64::from(self.data.remaining_ms))
    }

    /// Compare with the last sequence, including a withdrawn channel.
    pub(crate) fn validate(&self, next: &Self) -> Result<(), Error> {
        let old = self.data;
        let new = next.data;
        match new.seq.wrapping_sub(old.seq) {
            0 if old.state == new.state && old.value == new.value => Err(Error::Duplicate),
            1..=32767 => Ok(()),
            _ => Err(Error::Stale),
        }
    }
}
