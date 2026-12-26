//! The part of the controller for the curve of Auto and Sleep: its anchors from the speed table,
//! its two parameter sets, and the conditional commands of the host (`91:31` to `91:33`).
use super::{AutoPolicy, CAUSE_CONTEXT, CAUSE_INTENT, Controller, field};
use crate::curve::{self, ANCHORS, CurveParams, CurveSet};
use crate::profile::{AirSample, Rpm};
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
    /// The curve is not active on this board.
    Unsupported,
    /// The state the request was conditional on has changed.
    Stale,
}

impl Controller {
    /// Whether the board has a curve: the host may write its parameters.
    #[must_use]
    pub fn curve_ready(&self) -> bool {
        self.anchor_y().is_some()
    }
    /// Whether the curve runs in place of the Auto steps and the fixed Sleep speed: from the
    /// first parameters the host wrote since the start.
    #[must_use]
    pub fn curve_active(&self) -> bool {
        self.curve_ready() && (self.auto.rev != 0 || self.sleep.rev != 0)
    }
    /// PM2.5 of the curve anchors: 0 and the limits between the Auto bands.
    #[must_use]
    pub fn anchor_x(&self) -> [u16; ANCHORS] {
        let [b1, b2, b3, b4, b5] = match self.policy {
            AutoPolicy::Mb3(Some(cal)) => cal.limits,
            AutoPolicy::Mb3(None) => return curve::STOCK_X,
            AutoPolicy::Profile(profile) => profile.pm25_limits,
        };
        [0, b1, b2, b3, b4, b5]
    }
    /// Speeds in the units of the wire curve. Integer rounding stays identical
    /// to deployed 3H controllers through every step of the ramp.
    #[must_use]
    pub fn anchor_y(&self) -> Option<[u16; ANCHORS]> {
        let resolution = self.rpm_per_curve_unit();
        Some(
            self.speeds?
                .auto_rpm
                .map(|rpm| rpm.checked_div(resolution).unwrap_or(0)),
        )
    }
    /// Auto speed for the band of the coarse particles, 0 without them.
    #[must_use]
    pub fn coarse_floor(&self, sample: AirSample) -> u16 {
        let (AutoPolicy::Profile(profile), Some(table)) = (self.policy, &self.speeds) else {
            return 0;
        };
        let coarse = AirSample {
            pm25: None,
            ..sample
        };
        profile
            .band(coarse)
            .and_then(|band| table.auto_rpm.get(band))
            .copied()
            .unwrap_or(0)
    }
    /// Fallback Auto speed in wire units.
    #[must_use]
    pub fn auto_no_reading(&self) -> Option<u16> {
        match self.policy {
            AutoPolicy::Mb3(cal) => cal.map(|v| v.fallback_rpm / Rpm::RPM_PER_HZ),
            AutoPolicy::Profile(_) => Some(self.speeds?.sleep_rpm),
        }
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
    /// then `Unsupported` while the curve is inactive.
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
            CurveSet::Auto => self.auto = slot,
            CurveSet::Sleep => self.sleep = slot,
        }
        Ok(())
    }
    /// `91:32`: a context switch (`start = false`) or a start from off
    /// (`start = true`), conditional on the mode generation and the revision of the set.
    ///
    /// # Errors
    /// In order: `OutOfRange` for a pair other than (Auto, Auto) or (Sleep, Sleep) or revision 0;
    /// `Unsupported` while the curve is inactive; `Stale` when the generation or the revision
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
