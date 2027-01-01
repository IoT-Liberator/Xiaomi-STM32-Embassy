//! The part of the controller for the curve of Auto and Sleep: its anchors from the speed table,
//! its two parameter sets, and the conditional commands of the host (`91:31` to `91:33`).
use super::{CAUSE_CONTEXT, CAUSE_INTENT, Controller, field};
use crate::curve::{ANCHORS, CurveParams, CurveSet, PM25_ANCHORS, Response};
use crate::profile::{AirSample, coarse_band};
use crate::settings::{Mode, Request};

/// One curve parameter set with the host revision that set it; revision 0 is the boot default.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CurveSlot {
    /// Host revision; 0 = MCU default.
    pub rev: u16,
    /// Parameters.
    pub params: CurveParams,
}

/// Why a curve command was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CurveReject {
    /// A value is out of range, or the request is malformed.
    OutOfRange,
    /// The speed calibration is unavailable.
    Unsupported,
    /// The state the request was conditional on has changed.
    Stale,
}

impl Controller {
    /// Whether the board has a curve: the host may write its parameters.
    #[must_use]
    pub fn curve_ready(&self) -> bool {
        self.speeds.is_some()
    }
    /// Whether calibrated Auto and Sleep use the curve.
    #[must_use]
    pub fn curve_active(&self) -> bool {
        self.curve_ready()
    }
    /// Shared PM2.5 anchors for every calibrated profile.
    #[must_use]
    pub const fn anchor_x(&self) -> [u16; ANCHORS] {
        PM25_ANCHORS
    }
    /// The normalized Auto targets in nominal RPM.
    #[must_use]
    pub fn anchor_y(&self) -> Option<[u16; ANCHORS]> {
        self.curve_anchors(CurveSet::Auto)
    }

    /// Preserve factory levels for a custom Sleep curve, independently of Auto.
    /// The default Sleep set starts at the calibrated minimum sleep speed.
    #[must_use]
    pub fn curve_anchors(&self, set: CurveSet) -> Option<[u16; ANCHORS]> {
        let table = self.speeds.as_ref()?;
        let mut rpm = match set {
            CurveSet::Auto => table.auto_rpm,
            CurveSet::Sleep => table.sleep_curve_rpm,
        };
        if set == CurveSet::Sleep && self.sleep.rev == 0 {
            let [first, ..] = &mut rpm;
            *first = table.sleep_rpm;
        }
        Some(rpm)
    }
    /// Auto speed for the band of the coarse particles, 0 without them.
    #[must_use]
    pub fn coarse_floor(&self, sample: AirSample) -> u16 {
        coarse_band(sample.coarse)
            .and_then(|band| self.speeds.as_ref()?.auto_rpm.get(band))
            .copied()
            .unwrap_or(0)
    }
    /// One curve set.
    #[must_use]
    pub const fn curve(&self, set: CurveSet) -> CurveSlot {
        match set {
            CurveSet::Auto => self.auto,
            CurveSet::Sleep => self.sleep,
        }
    }
    /// The set of the current mode, or `None` in manual and favorite.
    #[must_use]
    pub const fn current_set(&self) -> Option<CurveSet> {
        match self.settings.mode {
            Mode::Auto => Some(CurveSet::Auto),
            Mode::Sleep => Some(CurveSet::Sleep),
            Mode::Manual | Mode::Favorite => None,
        }
    }
    /// `91:31`: replace one set atomically.
    ///
    /// # Errors
    /// `OutOfRange` for revision 0, a value out of range or anchors that no longer increase;
    /// then `Unsupported` without speed calibration.
    pub fn set_curve(
        &mut self,
        set: CurveSet,
        rev: u16,
        params: CurveParams,
    ) -> Result<(), CurveReject> {
        if rev == 0 || params.shifted(self.anchor_x()).is_none() {
            return Err(CurveReject::OutOfRange);
        }
        if !self.curve_ready() {
            return Err(CurveReject::Unsupported);
        }
        let slot = CurveSlot { rev, params };
        match set {
            CurveSet::Auto => {
                self.auto = slot;
                self.auto_response = Response::Anchored;
            }
            CurveSet::Sleep => self.sleep = slot,
        }
        Ok(())
    }
    /// Custom replaces the same Auto slot as a preset, with a different PM response.
    ///
    /// # Errors
    /// Same validation and calibration requirements as `set_curve`.
    pub fn set_custom_auto(&mut self, rev: u16, params: CurveParams) -> Result<(), CurveReject> {
        self.set_curve(CurveSet::Auto, rev, params)?;
        self.auto_response = Response::Bezier;
        Ok(())
    }

    /// Sleep always retains its independent anchored response.
    #[must_use]
    pub const fn response(&self, set: CurveSet) -> Response {
        match set {
            CurveSet::Auto => self.auto_response,
            CurveSet::Sleep => Response::Anchored,
        }
    }

    /// `91:32`: a context switch (`start = false`) or a start from off
    /// (`start = true`), conditional on the mode generation and the revision of the set.
    ///
    /// # Errors
    /// In order: `OutOfRange` for a pair other than (Auto, Auto) or (Sleep, Sleep) or revision 0;
    /// `Unsupported` without speed calibration; `Stale` when the generation or the revision
    /// differ, or for a switch the power is off or the mode is neither Auto nor Sleep, or for a
    /// start the power is on.
    pub fn set_mode_if(
        &mut self,
        mode: Mode,
        expect_gen: u16,
        require_set: CurveSet,
        require_rev: u16,
        start: bool,
    ) -> Result<bool, CurveReject> {
        let pair = matches!(
            (mode, require_set),
            (Mode::Auto, CurveSet::Auto) | (Mode::Sleep, CurveSet::Sleep)
        );
        if !pair || require_rev == 0 {
            return Err(CurveReject::OutOfRange);
        }
        if !self.curve_ready() {
            return Err(CurveReject::Unsupported);
        }
        let stale = self.mode_gen != expect_gen
            || self.curve(require_set).rev != require_rev
            || if start {
                self.settings.power
            } else {
                !self.settings.power || self.current_set().is_none()
            };
        if stale {
            return Err(CurveReject::Stale);
        }
        let mut next = self.settings;
        next.mode = mode;
        self.requested |= field(Request::SetMode(mode));
        if start {
            self.requested |= field(Request::SetPower(true));
            next.power = true;
            self.mode_gen = self.mode_gen.wrapping_add(1);
            Ok(self.commit(next, CAUSE_INTENT))
        } else {
            Ok(self.commit(next, CAUSE_CONTEXT))
        }
    }
    /// `91:33`: power and/or mode, conditional on the mode generation, for any mode.
    /// Power is applied first, then the mode; the generation grows by exactly one.
    ///
    /// # Errors
    /// `OutOfRange` when both are `None`, `Unsupported` for absent Manual mode,
    /// or `Stale` when the generation differs.
    pub fn set_if_gen(
        &mut self,
        expect_gen: u16,
        power: Option<bool>,
        mode: Option<Mode>,
    ) -> Result<bool, CurveReject> {
        if power.is_none() && mode.is_none() {
            return Err(CurveReject::OutOfRange);
        }
        if mode == Some(Mode::Manual) && !self.has_manual() {
            return Err(CurveReject::Unsupported);
        }
        if self.mode_gen != expect_gen {
            return Err(CurveReject::Stale);
        }
        let mut next = self.settings;
        if let Some(power) = power {
            self.requested |= field(Request::SetPower(power));
            next.power = power;
        }
        if let Some(mode) = mode {
            self.requested |= field(Request::SetMode(mode));
            next.mode = mode;
        }
        self.mode_gen = self.mode_gen.wrapping_add(1);
        Ok(self.commit(next, CAUSE_INTENT))
    }
}
