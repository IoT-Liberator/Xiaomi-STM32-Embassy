//! SGP30 wire format. The adaptive index and the native TVOC concentration
//! come from separate commands. Only the concentration is expressed in ppb.
//! The ethanol signal feeds a running baseline, bounded response and adaptive
//! smoothing. One step is one sample period. No clock or I²C ownership here.
use drv_sensirion::{FrameError, Reading, crc8};

/// Seven-bit address on the climate bus.
pub const ADDRESS: u8 = 0x58;
/// Serial number, 3 words with CRC.
pub const SERIAL: [u8; 2] = [0x36, 0x82];
/// Feature set, one word with CRC.
pub const FEATURES: [u8; 2] = [0x20, 0x2f];
/// Start only after the product and command set have been checked.
pub const START: [u8; 2] = [0x20, 0x03];
/// Request two raw signals for the adaptive index.
pub const MEASURE_RAW: [u8; 2] = [0x20, 0x50];
/// Request two processed words, of which only the second is TVOC.
pub const MEASURE_IAQ: [u8; 2] = [0x20, 0x08];

/// Maximum command time for qualified IAQ revisions, in milliseconds.
/// Other variants recognized by the raw driver stay on the raw path.
#[must_use]
pub const fn iaq_delay_ms(features: u16) -> Option<u64> {
    match features {
        0x0009 => Some(50),
        0x0020..=0x0022 => Some(12),
        _ => None,
    }
}

/// The preliminary SGP30 command table specifies longer conversions.
#[must_use]
pub const fn raw_delay_ms(features: u16) -> u64 {
    if features == 0x0009 { 200 } else { 25 }
}

/// Native IAQ startup state. Never restored from the index's EEPROM history.
pub struct Iaq {
    started_ms: u64,
    saw_startup: bool,
}

impl Iaq {
    /// Record the end of the initialization command.
    #[must_use]
    pub const fn started(started_ms: u64) -> Self {
        Self {
            started_ms,
            saw_startup: false,
        }
    }

    /// Check the SGP30 response and its documented output ranges. A raw
    /// command has the same frame size and CRC, but a different reply during
    /// the first 15 seconds. The fixed startup zero is not a measurement.
    pub fn ppb(&mut self, frame: &[u8; 6], at_ms: u64) -> Result<Option<u16>, FrameError> {
        let &[a, b, c, d, e, f] = frame;
        let first = word([a, b, c])?;
        let tvoc = word([d, e, f])?;
        if at_ms.saturating_sub(self.started_ms) < 15_000 {
            if (first, tvoc) != (400, 0) {
                return Err(FrameError::Invalid);
            }
            self.saw_startup = true;
            return Ok(None);
        }
        if !self.saw_startup || !(400..=60_000).contains(&first) || tvoc > 60_000 {
            return Err(FrameError::Invalid);
        }
        Ok(Some(tvoc))
    }
}

fn word([hi, lo, crc]: [u8; 3]) -> Result<u16, FrameError> {
    if crc8([hi, lo]) != crc {
        return Err(FrameError::Crc);
    }
    Ok(u16::from_be_bytes([hi, lo]))
}

/// Validate the feature word and serial response. Do not retain device identity.
pub fn identify(serial: &[u8; 9], features: &[u8; 3]) -> Result<u16, FrameError> {
    for chunk in serial.as_chunks::<3>().0 {
        word(*chunk)?;
    }
    let version = word(*features)?;
    if !(9..=63).contains(&(version & 0xf1ff)) {
        return Err(FrameError::Invalid);
    }
    Ok(version)
}

/// Only the second accepted feature family supports humidity compensation.
/// Pass None as the climate input on sensors without that command.
#[must_use]
pub const fn supports_compensation(features: u16) -> bool {
    matches!(features & 0xf1ff, 32..=63)
}

/// Gas response to one validated raw measurement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GasSample {
    /// Unitless index after adaptive filtering.
    pub voc_index: u16,
    /// Absolute-humidity command when a climate sample is available on the sixth period.
    pub compensate: Option<[u8; 5]>,
}

/// Saturated water-vapour density in mg/m³ at ten-degree intervals
/// from -20 °C through 70 °C. Smartmi interpolates before applying RH.
const DENSITY: [u32; 10] = [
    1078, 2364, 4849, 9383, 17243, 30264, 50983, 82785, 130048, 198277,
];

/// Encode the Smartmi absolute-humidity compensation command. Use the same
/// integer-degree and whole-percent inputs as the controller and preserve
/// its fixed-point approximation. Keep temperatures signed at the origin.
#[must_use]
pub fn compensation(reading: Reading) -> [u8; 5] {
    let degrees = (i32::from(reading.temp_decic) + 5).div_euclid(10);
    let offset = (degrees + 20).clamp(0, 90) as usize;
    let i = offset / 10;
    let mut density = DENSITY[i];
    if i + 1 < DENSITY.len() {
        density += (DENSITY[i + 1] - density) * (offset % 10) as u32 / 10;
    }
    let rh = u32::from(reading.rh_permille.min(1000) / 10);
    let scaled_rh = (rh * 1000 * 82) >> 13;
    let absolute_mg = scaled_rh * density / 1000;
    let ticks = ((u64::from(absolute_mg) * 0x418900) >> 24) as u16;
    let [a, b] = ticks.to_be_bytes();
    [0x20, 0x61, a, b, crc8([a, b])]
}

fn logistic(x: f32) -> f32 {
    if x < -50.0 {
        1.0
    } else if x > 50.0 {
        0.0
    } else {
        1.0 / (1.0 + libm::expf(x))
    }
}

fn mix(old: f32, new: f32, alpha: f32) -> f32 {
    old * (1.0 - alpha) + new * alpha
}

/// The volatile and retained components of Smartmi's gas estimator.
pub struct Gas {
    /// The mean is split to avoid losing small changes to f32 rounding.
    origin: f32,
    delta: f32,
    variance: f32,
    elapsed: f32,
    gating_age: f32,
    gated: f32,
    fast: f32,
    slow: f32,
    value: f32,
    count: u8,
    passes: u8,
    ready: bool,
}

impl Default for Gas {
    fn default() -> Self {
        Self::new()
    }
}
impl Gas {
    /// Initial conditions for a cold start.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            origin: 0.,
            delta: 0.,
            variance: 160000.,
            elapsed: 0.,
            gating_age: 0.,
            gated: 0.,
            fast: 0.,
            slow: 0.,
            value: 0.,
            count: 0,
            passes: 15,
            ready: false,
        }
    }

    /// The six little-endian float words in Smartmi slots 0x3a..0x3e, 0x38.
    #[must_use]
    pub fn state(&self) -> [u8; 24] {
        let mut bytes = [0; 24];
        let values = [
            self.origin + self.delta,
            self.variance,
            self.elapsed,
            self.gating_age,
            self.gated,
            self.value,
        ];
        for (dst, value) in bytes.as_chunks_mut::<4>().0.iter_mut().zip(values) {
            dst.copy_from_slice(&value.to_le_bytes());
        }
        bytes
    }

    /// Resume the six retained quantities after the short restart used by
    /// Smartmi. Seed the volatile filters from the last published value.
    #[must_use]
    pub fn restore(bytes: &[u8; 24]) -> Option<Self> {
        let mut state = [0.; 6];
        for (dst, word) in state.iter_mut().zip(bytes.as_chunks::<4>().0) {
            *dst = f32::from_le_bytes(*word);
            if !dst.is_finite() || *dst < 0. {
                return None;
            }
        }
        let [origin, variance, elapsed, gating_age, gated, value] = state;
        if origin == 0. || origin >= 65000. || value > 500. {
            return None;
        }
        Some(Self {
            origin,
            variance,
            elapsed,
            gating_age: gating_age + 30.,
            gated,
            fast: value,
            slow: value,
            value,
            ready: true,
            passes: 60,
            ..Self::new()
        })
    }

    /// Decode both CRCs before advancing either the estimator or the sixth-read
    /// cadence. The humidity command belongs to the next sensor transaction.
    pub fn sample(
        &mut self,
        frame: &[u8; 6],
        climate: Option<Reading>,
    ) -> Result<GasSample, FrameError> {
        let &[a, b, c, d, e, f] = frame;
        // The hydrogen signal is only checked.
        word([a, b, c])?;
        let ethanol = word([d, e, f])?;
        if ethanol == 0 || ethanol >= 65000 {
            return Err(FrameError::Invalid);
        }
        // The first nonzero sample is repeated 60 times. The initial
        // 45 are the estimator's blackout interval, leaving 15 updates.
        // The retained estimator has already completed its blackout.
        let passes = core::mem::replace(&mut self.passes, 1);
        for _ in 0..passes {
            self.update(f32::from(ethanol));
        }
        self.count += 1;
        let compensate = if self.count == 6 {
            self.count = 0;
            climate.map(compensation)
        } else {
            None
        };
        Ok(GasSample {
            voc_index: self.value as u16,
            compensate,
        })
    }

    fn update(&mut self, signal: f32) {
        let spread = -(libm::sqrtf(self.variance) / 220.0 + 0.5);
        let normalized = (signal - (self.origin + self.delta)) / spread + 105.0;
        let index = 500.0 * logistic(-0.0065 * (normalized - 300.0));
        if !self.ready {
            self.fast = index;
            self.slow = index;
            self.value = index;
            self.origin = signal;
            self.ready = true;
            return;
        }
        self.fast = mix(self.fast, index, 1. / 21.);
        self.slow = mix(self.slow, index, 1. / 501.);
        let separation = (-0.2 * (self.fast - self.slow).abs()).max(-20.);
        let tau = 20.0 + 480.0 * libm::expf(separation);
        self.value = mix(self.value, index, 1. / (1. + tau));
        self.learn(signal);
    }

    fn learn(&mut self, signal: f32) {
        if self.delta.abs() >= 100.0 {
            self.origin += self.delta;
            self.delta = 0.;
        }
        self.elapsed += 1.;
        self.gating_age += 1.;
        let early = logistic(0.003 * (self.elapsed - 3240.));
        let steady = 1. / 43201.;
        let mean_rate = steady + (1. / 21. - steady) * early;
        let variance_rate =
            steady + (1. / 3601. - steady) * (logistic(0.0025 * (self.elapsed - 9000.)) - early);
        // High gas levels slow baseline adaptation. Long exposure restarts
        // the gate's learning window independently of the estimator clock.
        let gate = |age, rate, center| {
            let threshold = 340.0 + 170.0 * logistic(rate * (age - center));
            logistic(0.09 * (self.value - threshold))
        };
        let allow_mean = gate(self.gating_age, 0.003, 3240.);
        let allow_var = gate(self.gating_age, 0.0025, 9000.);
        self.gated = (self.gated + (1. - allow_mean) * 1.3 - 0.3).max(0.);
        if self.gated > 10800. {
            self.gating_age = 0.;
        }
        let weight = variance_rate * allow_var;
        let error = (signal - self.origin) - self.delta;
        self.variance = (1. - weight) * (self.variance + (weight * error) * error);
        self.delta += mean_rate * allow_mean * error;
    }
}
