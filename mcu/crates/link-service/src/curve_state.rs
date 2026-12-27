//! The state of the automatic curve as 91:30 reports it. The applications make the record in each
//! control pass and put it into the [`crate::Snapshot`].

use purifier_core::Controller;

use crate::mode_code;

/// What the curve layer produced in the latest control pass.
///
/// The target and ramp command are in whole fan-clock Hz on 3H and nominal
/// RPM on the other OLED models.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CurveOutput {
    /// One-minute PM2.5 mean in 0.1 µg/m³.
    pub pm25_avg_x10: Option<u16>,
    /// Target after cap and dead band; 0 outside the curve rows.
    pub curve_target: u16,
    /// Command after the ramp; 0 outside the curve rows.
    pub ramp_cmd: u16,
}

/// The fields of 91:30 in their order (`MIIO_EXTENSIONS.md` §5).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CurveState {
    /// The fields; `None` is an absent optional value.
    pub fields: [Option<i32>; miio_device::CURVE_FIELDS],
    /// The speed table is ready, setting mask `0x02` in capabilities property `91:2`.
    pub ready: bool,
}

/// The 91:30 record for the controller and the latest curve pass.
#[must_use]
pub fn curve_state(ctl: &Controller, out: CurveOutput) -> CurveState {
    let settings = ctl.settings();
    let set = |set| {
        let slot = ctl.curve(set);
        [
            i32::from(slot.rev),
            i32::from(slot.params.gamma_x100),
            i32::from(slot.params.offset),
            i32::from(slot.params.cap),
        ]
    };
    let [a0, a1, a2, a3] = set(purifier_core::CurveSet::Auto);
    let [s0, s1, s2, s3] = set(purifier_core::CurveSet::Sleep);
    CurveState {
        fields: [
            Some(i32::from(settings.power)),
            Some(i32::from(mode_code(settings.mode))),
            Some(i32::from(ctl.mode_gen())),
            Some(i32::from(ctl.last_mode_cause())),
            Some(i32::from(ctl.curve_active())),
            Some(a0),
            Some(a1),
            Some(a2),
            Some(a3),
            Some(s0),
            Some(s1),
            Some(s2),
            Some(s3),
            out.pm25_avg_x10.map(i32::from),
            Some(i32::from(out.curve_target)),
            Some(i32::from(out.ramp_cmd)),
        ],
        ready: ctl.curve_ready(),
    }
}
