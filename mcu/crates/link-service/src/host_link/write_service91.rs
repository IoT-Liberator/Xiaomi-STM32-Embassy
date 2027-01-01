//! Service 91 writes for pairing, identify, curves and particle diagnostics.
//! `Device::service91_hex_write` in `miio-device/src/device/service91_hex.rs` checks
//! the single-property SET syntax. The current UART conveys no authenticated
//! caller origin, so this path always supplies `Origin::Radio`. The monitor
//! in `particle-diagnostics/src/wire.rs` uses that origin for passive capture
//! and requires a separate local grant for active operations.

use miio_device::{PropertyWrite, WrittenValue, code};
use purifier_core::Controller;

use super::HostLink;

use crate::IDENTIFY_MAX_S;

impl HostLink {
    /// The quoted value of property `index` of the pending set, whole; `None` otherwise.
    fn text_of(&self, index: usize) -> Option<&[u8]> {
        (self.miio.pending_text_index() == index && self.miio.pending_text_complete())
            .then(|| self.miio.pending_text())
    }

    /// A write of service 91. See `docs/protocols/service-91/README.md` and
    /// `docs/protocols/service-91/particle-diagnostics.md`.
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
            if !self.miio.profile().display {
                return code::UNKNOWN;
            }
            return match crate::qr::parse(text) {
                Ok(request) => {
                    self.qr = Some(request);
                    code::OK
                }
                Err(status) => status,
            };
        }
        let status =
            crate::apply_curve_write(ctl, piid, text, self.curve_ready, self.start_interlock);
        if piid == 31 && status == code::OK {
            self.miio.owe_curve_report();
        }
        status
    }
}
