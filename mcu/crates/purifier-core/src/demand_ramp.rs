//! Arbitration of fixed and continuous fan commands, with the dead band and
//! the ramp of the curve (`docs/apps/purifier/auto-curve.md`). The control cycles of `purifier-runtime` call it.
//!
//! The demand handed to the supervisor is given by the first row that holds:
//!
//! | Row | Condition | Demand |
//! |---|---|---|
//! | 1 | latched motor fault, door not closed, stall backoff | 0 |
//! | 2 | power off | 0 |
//! | 3 | firmware update hold | 0 |
//! | 4 | manual or favorite mode | the speed of the table |
//! | 5 | Auto or Sleep, missing calibration | 0 |
//! | 6 | Auto without a usable PM2.5 input | the first anchor, raised to the applicable coarse or gas floor and capped |
//! | 7 | Sleep without a usable PM2.5 input | y₀ |
//! | 8 | Auto or Sleep with a usable PM2.5 input | the curve of the set, at least the floor, at most the cap |
//!
//! Rows 1–5 apply in the pass that sees them. Rows 6–8 are evaluated, and the ramp advances,
//! on a 100 ms tick. Entering rows 6–8, or changing row, set or parameters among them, takes
//! the new target at once (no dead band); a ramp entered from rows 1–3 starts at y₀, one entered
//! from row 4 at the last demand, limited to `[y₀, y₅]`, and any start above the cap starts
//! at the cap. Within one row the target moves only by at least the dead band.

use crate::curve::{self, ANCHORS, CurveParams, CurveSet};

/// Curve tick in milliseconds.
pub const TICK_MS: u64 = 100;
/// Ramp up: the whole span in this many ticks (17.6 s).
pub const RAMP_UP_TICKS: u32 = 176;
/// Ramp down: the whole span in this many ticks (35.2 s).
pub const RAMP_DOWN_TICKS: u32 = 352;
/// Dead band in hundredths of the span, at least one unit.
pub const DEAD_BAND_PER_SPAN: u32 = 100;
/// Most catch-up ticks taken in one pass.
const MAX_CATCH_UP: u32 = 64;

/// Row of the precedence table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    /// 1: an inhibit of the supervisor.
    Inhibit,
    /// 2: power off.
    Off,
    /// 3: firmware update hold.
    UpdateHold,
    /// 4: manual or favorite mode.
    Manual,
    /// 5: Auto or Sleep with no speed calibration.
    Uncalibrated,
    /// 6: Auto, no usable PM2.5 input.
    AutoNoReading,
    /// 7: Sleep, no usable PM2.5 input.
    SleepNoReading,
    /// 8: the curve.
    Curve,
}

impl Row {
    /// Whether the row runs the curve layer (rows 6–8).
    #[must_use]
    pub const fn curve(self) -> bool {
        matches!(
            self,
            Self::AutoNoReading | Self::SleepNoReading | Self::Curve
        )
    }
    const fn stops(self) -> bool {
        matches!(
            self,
            Self::Inhibit | Self::Off | Self::UpdateHold | Self::Uncalibrated
        )
    }
}

/// Curve data while the curve is active.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Active {
    /// Shape of the selected PM2.5 response.
    pub response: curve::Response,
    /// Anchor PM2.5 before the offset.
    pub x: [u16; ANCHORS],
    /// Anchor speeds.
    pub y: [u16; ANCHORS],
}

/// What one pass of the control loop knows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Inputs {
    /// Time of the pass.
    pub now_ms: u64,
    /// Row 1 holds now, or held at some point since the previous pass.
    pub inhibit: bool,
    /// Power is off now, or was off at some point since the previous pass.
    pub off: bool,
    /// A firmware update hold is active.
    pub update_hold: bool,
    /// The set of the current mode, or `None` in manual and favorite.
    pub set: Option<CurveSet>,
    /// Parameters of that set.
    pub params: CurveParams,
    /// Curve data, or `None` while the curve is inactive.
    pub active: Option<Active>,
    /// Usable PM2.5 in tenths of µg/m³.
    pub pm25_x10: Option<u16>,
    /// The requested speed in Manual or Favorite.
    pub fixed: u16,
    /// Highest eligible coarse or gas speed request in Auto, before the cap.
    pub floor: u16,
}

/// Result of a pass.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Output {
    /// Demand before the supervisor.
    pub demand: u16,
    /// Accepted target after cap and dead band; 0 outside rows 6–8.
    pub curve_target: u16,
    /// Command after the ramp; 0 outside rows 6–8.
    pub ramp_cmd: u16,
}

/// What the curve layer produced in the latest control pass.
///
/// Speed values are nominal RPM, before conversion to a hardware timer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CurveOutput {
    /// One-minute PM2.5 mean in 0.1 µg/m³.
    pub pm25_avg_x10: Option<u16>,
    /// Target after cap and dead band; 0 outside the curve rows.
    pub curve_target: u16,
    /// Command after the ramp; 0 outside the curve rows.
    pub ramp_cmd: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Key {
    row: Row,
    response: curve::Response,
    set: CurveSet,
    params: CurveParams,
    y: [u16; ANCHORS],
}

/// State of the layer between passes.
#[derive(Clone, Debug)]
pub struct Layer {
    key: Option<Key>,
    accepted: u16,
    /// Ramp accumulator, command × 256.
    acc_q8: u32,
    next_tick_ms: u64,
    /// The last non-curve row was 1–3.
    from_stop: bool,
    published: u16,
}

impl Default for Layer {
    fn default() -> Self {
        Self::new()
    }
}

impl Layer {
    /// Layer at start-up, as after an inhibit.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            key: None,
            accepted: 0,
            acc_q8: 0,
            next_tick_ms: 0,
            from_stop: true,
            published: 0,
        }
    }

    /// The row that holds for `inputs`.
    #[must_use]
    pub fn row(inputs: &Inputs) -> Row {
        if inputs.inhibit {
            Row::Inhibit
        } else if inputs.off {
            Row::Off
        } else if inputs.update_hold {
            Row::UpdateHold
        } else {
            match (inputs.set, inputs.active) {
                (None, _) => Row::Manual,
                (Some(_), None) => Row::Uncalibrated,
                (Some(_), Some(_)) if inputs.pm25_x10.is_some() => Row::Curve,
                (Some(CurveSet::Auto), Some(_)) => Row::AutoNoReading,
                (Some(CurveSet::Sleep), Some(_)) => Row::SleepNoReading,
            }
        }
    }

    /// Time of the next curve tick while rows 6–8 run.
    #[must_use]
    pub fn next_tick_ms(&self) -> Option<u64> {
        self.key.map(|_| self.next_tick_ms)
    }

    /// One pass of the control loop.
    pub fn step(&mut self, inputs: &Inputs) -> Output {
        self.step_with_source_change(inputs, false)
    }

    /// An expired or revoked external producer cannot leave its target in
    /// the dead band. Accept the new target immediately and preserve the
    /// ramp accumulator, timing, cap and all inhibit conditions.
    pub fn step_with_source_change(&mut self, inputs: &Inputs, retired: bool) -> Output {
        let row = Self::row(inputs);
        let (Some(set), Some(active), true) = (inputs.set, inputs.active, row.curve()) else {
            self.key = None;
            self.from_stop = row.stops();
            self.published = if row.stops() { 0 } else { inputs.fixed };
            return Output {
                demand: self.published,
                ..Output::default()
            };
        };
        let Some(x) = inputs.params.shifted(active.x) else {
            self.key = None;
            self.from_stop = true;
            self.published = 0;
            return Output::default();
        };
        let y = active.y;
        let y0 = y.first().copied().unwrap_or(0);
        let y5 = y.last().copied().unwrap_or(0);
        let cap = curve::cap_speed(y, inputs.params.cap);
        let floor = if set == CurveSet::Auto {
            inputs.floor.min(cap)
        } else {
            0
        };
        let target = match row {
            Row::AutoNoReading => y0.max(floor).min(cap),
            Row::SleepNoReading => y0,
            _ => inputs
                .pm25_x10
                .map_or(y0, |m| active.response.rpm(x, y, inputs.params, m))
                .max(floor)
                .min(cap),
        };
        let key = Key {
            row,
            response: active.response,
            set,
            params: inputs.params,
            y,
        };
        if self.key.is_none() {
            let start = if self.from_stop {
                y0
            } else {
                self.published.clamp(y0, y5.max(y0))
            };
            self.acc_q8 = u32::from(start) << 8;
            self.next_tick_ms = inputs.now_ms.saturating_add(TICK_MS);
        }
        if retired || self.key != Some(key) {
            self.accepted = target;
            self.acc_q8 = self
                .acc_q8
                .clamp(u32::from(y0) << 8, u32::from(cap.max(y0)) << 8);
            self.key = Some(key);
        }
        let span = u32::from(y5.saturating_sub(y0));
        let mut ticks = 0;
        while inputs.now_ms >= self.next_tick_ms && ticks < MAX_CATCH_UP {
            let band = span
                .saturating_add(DEAD_BAND_PER_SPAN / 2)
                .checked_div(DEAD_BAND_PER_SPAN)
                .unwrap_or(0)
                .max(1);
            if u32::from(target.abs_diff(self.accepted)) >= band {
                self.accepted = target;
            }
            self.accepted = self.accepted.max(floor);
            self.ramp(span);
            self.next_tick_ms = self.next_tick_ms.saturating_add(TICK_MS);
            ticks = ticks.saturating_add(1);
        }
        if ticks == MAX_CATCH_UP {
            self.next_tick_ms = inputs.now_ms.saturating_add(TICK_MS);
        }
        let ramp_cmd = u16::try_from(self.acc_q8 >> 8).unwrap_or(u16::MAX);
        self.from_stop = false;
        self.published = ramp_cmd;
        Output {
            demand: ramp_cmd,
            curve_target: self.accepted,
            ramp_cmd,
        }
    }

    fn ramp(&mut self, span: u32) {
        let goal = u32::from(self.accepted) << 8;
        let span_q8 = span.saturating_mul(256);
        if goal > self.acc_q8 {
            let step = (span_q8 / RAMP_UP_TICKS).max(256);
            self.acc_q8 = self.acc_q8.saturating_add(step).min(goal);
        } else {
            let step = (span_q8 / RAMP_DOWN_TICKS).max(256);
            self.acc_q8 = self.acc_q8.saturating_sub(step).max(goal);
        }
    }
}
