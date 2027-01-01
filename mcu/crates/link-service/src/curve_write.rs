//! Service 91 conditional control. Both UART front ends validate the same
//! CSV fields before touching the controller or advancing a generation.
use crate::mode_from_code;
use miio_device::code;
use purifier_core::{Controller, CurveReject, CurveSet};

/// Current qualified motor inhibits, sampled before processing a host write.
#[derive(Clone, Copy, Default)]
pub struct StartInterlock {
    /// A qualified guard contact is open.
    pub contact_open: bool,
    /// A motor fault requires acknowledgement.
    pub latched: bool,
}

/// Apply 91:31–33, returning the MIoT status. A board that inhibits
/// remote starts can still turn off and tune a curve.
pub fn apply_curve_write(
    ctl: &mut Controller,
    piid: u16,
    text: &[u8],
    ready: bool,
    interlock: StartInterlock,
) -> i32 {
    let allow_start = !interlock.contact_open && !interlock.latched;
    let mut fields = [None::<i32>; 5];
    let Some(n) = csv(text, &mut fields) else {
        return code::BAD_VALUE;
    };
    let accepted = match (piid, n, fields) {
        (31, 5, [Some(set), Some(rev), Some(gamma), Some(offset), Some(cap)]) => {
            if !ready {
                return code::UNKNOWN;
            }
            let (Ok(rev), Ok(gamma_x100), Ok(offset), Ok(cap)) = (
                u16::try_from(rev),
                u16::try_from(gamma),
                i8::try_from(offset),
                u8::try_from(cap),
            ) else {
                return code::BAD_VALUE;
            };
            let params = purifier_core::CurveParams {
                gamma_x100,
                offset,
                cap,
            };
            // Selector 2 chooses the response for the existing Auto slot.
            // It is never a third operating mode or a 91:32 selector.
            if set == 2 {
                ctl.set_custom_auto(rev, params)
            } else if let Some(set) = curve_set(set) {
                ctl.set_curve(set, rev, params)
            } else {
                return code::BAD_VALUE;
            }
        }
        (32, 5, [Some(mode), Some(expect), Some(set), Some(rev), Some(start)]) => {
            if !ready {
                return code::UNKNOWN;
            }
            let (Some(mode), Ok(expect), Some(set), Ok(rev), Some(start)) = (
                mode_from_code(mode),
                u16::try_from(expect),
                curve_set(set),
                u16::try_from(rev),
                flag(start),
            ) else {
                return code::BAD_VALUE;
            };
            if start && !allow_start {
                return code::STALE;
            }
            ctl.set_mode_if(mode, expect, set, rev, start).map(|_| ())
        }
        (33, 3, [Some(expect), power, mode, ..]) => {
            let Ok(expect) = u16::try_from(expect) else {
                return code::BAD_VALUE;
            };
            let power = match power.map(flag) {
                Some(None) => return code::BAD_VALUE,
                other => other.flatten(),
            };
            let mode = match mode.map(mode_from_code) {
                Some(None) => return code::BAD_VALUE,
                other => other.flatten(),
            };
            if power == Some(true) && !allow_start {
                return code::STALE;
            }
            ctl.set_if_gen(expect, power, mode).map(|_| ())
        }
        _ => return code::BAD_VALUE,
    };
    match accepted {
        Ok(()) => code::OK,
        Err(CurveReject::OutOfRange) => code::BAD_VALUE,
        Err(CurveReject::Unsupported) => code::UNKNOWN,
        Err(CurveReject::Stale) => code::STALE,
    }
}

/// Split `a,b,-,c` into `fields`; `-` is `None`. The number of fields, or `None` when a field is
/// not an integer or `-`, or there are more fields than room.
fn csv(text: &[u8], fields: &mut [Option<i32>]) -> Option<usize> {
    let mut n = 0usize;
    for part in text.split(|&b| b == b',') {
        let slot = fields.get_mut(n)?;
        *slot = if part == b"-" {
            None
        } else {
            Some(core::str::from_utf8(part).ok()?.parse::<i32>().ok()?)
        };
        n = n.checked_add(1)?;
    }
    Some(n)
}

const fn curve_set(value: i32) -> Option<CurveSet> {
    match value {
        0 => Some(CurveSet::Auto),
        1 => Some(CurveSet::Sleep),
        _ => None,
    }
}

const fn flag(value: i32) -> Option<bool> {
    match value {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}
