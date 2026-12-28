//! Service 91 writes for pairing, identify, curves and particle diagnostics.
//! `Device::service91_hex_write` in `miio-device/src/device/service91_hex.rs` checks
//! the single-property SET syntax. The current UART conveys no authenticated
//! caller origin, so this path always supplies `Origin::Radio`. The monitor
//! in `particle-diagnostics/src/wire.rs` uses that origin for passive capture
//! and requires a separate local grant for active operations.

use miio_device::{PropertyWrite, WrittenValue, code};
use purifier_core::{Controller, CurveReject, CurveSet};

use super::HostLink;
use crate::mode_from_code;

/// Longest identify 91:21 accepts, in seconds.
pub const IDENTIFY_MAX_S: u16 = 600;

impl HostLink {
    /// The quoted value of property `index` of the pending set, whole; `None` otherwise.
    fn text_of(&self, index: usize) -> Option<&[u8]> {
        (self.miio.pending_text_index() == index && self.miio.pending_text_complete())
            .then(|| self.miio.pending_text())
    }

    /// A write of service 91. See `docs/MIIO_EXTENSIONS.md` and
    /// `docs/PARTICLE_DIAGNOSTICS.md`.
    pub(super) fn write_service91_property(
        &mut self,
        ctl: &mut Controller,
        index: usize,
        prop: PropertyWrite,
    ) -> i32 {
        let piid = prop.piid;
        if !miio_device::service91_listed(piid) {
            return code::UNKNOWN;
        }
        if (50..=59).contains(&piid) {
            return self.write_air(piid);
        }
        if !miio_device::service91_writable(piid) {
            return code::NOT_WRITABLE;
        }
        if matches!(piid, 43 | 45) {
            if self.update_hold() {
                return code::BAD_VALUE;
            }
            let mut packet = [0; 48];
            let Some(data) = self
                .miio
                .service91_hex_write(&mut packet)
                .and_then(|n| packet.get(..n))
            else {
                return code::BAD_VALUE;
            };
            return if self.particles.as_mut().is_some_and(|sensor| {
                sensor.write(
                    self.received_ms,
                    particle_diagnostics::Origin::Radio,
                    piid,
                    data,
                )
            }) {
                code::OK
            } else {
                code::BAD_VALUE
            };
        }
        if piid == 21 {
            return match prop.value {
                WrittenValue::Int(n) if (0..=i32::from(IDENTIFY_MAX_S)).contains(&n) => {
                    self.identify = u16::try_from(n).ok();
                    code::OK
                }
                _ => code::BAD_VALUE,
            };
        }
        let Some(text) = self
            .text_of(index)
            .filter(|_| prop.value == WrittenValue::Text)
        else {
            return code::BAD_VALUE;
        };
        if piid == 20 {
            return match crate::qr::parse(text) {
                Ok(request) => {
                    self.qr = Some(request);
                    code::OK
                }
                Err(status) => status,
            };
        }
        let mut fields = [None::<i32>; 5];
        let Some(n) = csv(text, &mut fields) else {
            return code::BAD_VALUE;
        };
        let accepted = match (piid, n, fields) {
            (31, 5, [Some(set), Some(rev), Some(gamma), Some(offset), Some(cap)]) => {
                if !self.curve_ready {
                    return code::UNKNOWN;
                }
                let (Some(set), Ok(rev), Ok(gamma_x100), Ok(offset), Ok(cap)) = (
                    curve_set(set),
                    u16::try_from(rev),
                    u16::try_from(gamma),
                    i8::try_from(offset),
                    u8::try_from(cap),
                ) else {
                    return code::BAD_VALUE;
                };
                let result = ctl.set_curve(
                    set,
                    rev,
                    purifier_core::CurveParams {
                        gamma_x100,
                        offset,
                        cap,
                    },
                );
                if result.is_ok() {
                    // Also when the set is the same as before.
                    self.miio.owe_curve_report();
                }
                result
            }
            (32, 5, [Some(mode), Some(expect), Some(set), Some(rev), Some(start)]) => {
                if !self.curve_ready {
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
