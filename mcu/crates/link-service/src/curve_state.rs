//! The state of the automatic curve as 91:30 reports it. The applications make the record in each
//! control pass and put it into the [`crate::Snapshot`].

use purifier_core::Controller;

use crate::mode_code;

/// What the curve layer produced in the latest control pass.
///
/// Speeds are always in RPM. Only the MIIO encoder selects a wire unit.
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
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CurveState {
    /// The snapshot retains full RPM precision until transmission.
    pub record: miio_device::CurveRecord,
    /// The speed table is ready, setting mask `0x02` in capabilities property `91:2`.
    pub ready: bool,
}

impl CurveState {
    /// The v17 dialect reports the target and ramp in whole fan-clock Hz.
    /// The mean and the two curve parameter sets have identical encodings.
    pub(crate) fn wire_fields(
        self,
        dialect: miio_device::profile::Dialect,
    ) -> [Option<i32>; miio_device::CURVE_FIELDS] {
        let mut record = self.record;
        if dialect == miio_device::profile::Dialect::V17 {
            let (_, target, ramp) = &mut record.running;
            *target /= purifier_core::profile::Rpm::RPM_PER_HZ;
            *ramp /= purifier_core::profile::Rpm::RPM_PER_HZ;
        }
        record.fields()
    }
}

/// The 91:30 record for the controller and the latest curve pass.
#[must_use]
pub fn curve_state(ctl: &Controller, out: CurveOutput) -> CurveState {
    CurveState {
        record: curve_record(ctl, out),
        ready: ctl.curve_ready(),
    }
}

/// Keep a compact form when returning this value through the numeric link.
#[must_use]
pub fn curve_record(ctl: &Controller, out: CurveOutput) -> miio_device::CurveRecord {
    let set = |set| {
        let slot = ctl.curve(set);
        (
            slot.rev,
            slot.params.gamma_x100,
            slot.params.offset,
            slot.params.cap,
        )
    };
    miio_device::CurveRecord {
        power: ctl.settings().power,
        mode: mode_code(ctl.settings().mode),
        generation: ctl.mode_gen(),
        cause: ctl.last_mode_cause(),
        active: ctl.curve_active(),
        auto: set(purifier_core::CurveSet::Auto),
        sleep: set(purifier_core::CurveSet::Sleep),
        running: (out.pm25_avg_x10, out.curve_target, out.ramp_cmd),
    }
}
